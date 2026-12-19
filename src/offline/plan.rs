use super::*;
use crate::{
    capacity,
    catalog::{ManifestPins, snapshot_id},
    manifest::{PackageVersion, VariantId},
    platform::{self, Status},
    resolve::{self, Constraint, project},
    terms::{LicenseTerms, Redistribution, Scope},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    env::consts::{ARCH, OS},
    fmt::Write,
};
use toml::Value;

struct Release {
    name: String,
    digest: Sha256Digest,
    manifest: Table,
}
type Catalog = BTreeMap<(PackageId, PackageVersion), Release>;

fn catalog(bundle: &Path) -> Result<(Catalog, Sha256Digest)> {
    let mut pins = ManifestPins::default();
    let mut entries = BTreeMap::new();
    let mut catalog = Catalog::new();
    for entry in fs::read_dir(bundle.join("catalog"))? {
        let entry = entry?;
        let file = entry
            .file_name()
            .into_string()
            .map_err(|_| "expected UTF-8 file name")?;
        let Some(name) = file.strip_suffix(".toml") else {
            continue;
        };
        name.parse::<RelativeFile>()?;
        if !entry.file_type()?.is_file() {
            return Err(format!("expected regular manifest {file}").into());
        }
        let bytes = fs::read(entry.path())?;
        let (id, version, manifest) = ManifestPins::parse(&bytes)?;
        let digest = pins
            .record(
                id.clone(),
                version.clone(),
                Sha256Digest::from_bytes(&bytes),
            )?
            .clone();
        entries.insert(file.parse::<RelativeFile>()?, digest.clone());
        if catalog
            .insert(
                (id, version),
                Release {
                    name: name.into(),
                    digest,
                    manifest,
                },
            )
            .is_some()
        {
            return Err(format!("duplicate release in {file}").into());
        }
    }
    Ok((catalog, snapshot_id(&entries)))
}

// These accessors only receive schema-checked manifest values.
fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().expect("validated string")
}
fn variant<'a>(release: &'a Release, id: &VariantId) -> Option<&'a Value> {
    let name = id.to_string();
    release.manifest["variants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| text(v, "id") == name)
}
struct Request {
    variant: VariantId,
    bounds: Vec<Constraint>,
    via: String,
}
type Selection = BTreeMap<PackageId, (PackageVersion, VariantId)>;

fn select(project: &project::Project, catalog: &Catalog) -> Result<Selection> {
    if let Some((a, b)) = project.first_variant_conflict() {
        return Err(format!("{} requires both {} and {}", a.id, a.variant, b.variant).into());
    }
    let mut pending = BTreeMap::new();
    for ((id, v), bounds) in project.constraints_by_target()? {
        pending.insert(
            id.clone(),
            Request {
                variant: v.clone(),
                bounds,
                via: id.to_string(),
            },
        );
    }
    if pending.is_empty() {
        return Err("expected at least one requirement".into());
    }
    let roots = pending.keys().cloned().collect();
    let mut selected = Selection::new();
    let mut graph = resolve::Dependencies::new();
    while let Some((id, request)) = pending.pop_first() {
        let available: BTreeSet<_> = catalog
            .iter()
            .filter(|((package, _), release)| {
                package == &id && variant(release, &request.variant).is_some()
            })
            .map(|((_, v), _)| v.clone())
            .collect();
        let version = resolve::select_release(&available, &request.bounds, None)
            .ok_or_else(|| {
                format!(
                    "no matching release for {} via {}",
                    request.variant, request.via
                )
            })?
            .clone();
        let value = variant(&catalog[&(id.clone(), version.clone())], &request.variant).unwrap();
        selected.insert(id.clone(), (version, request.variant));
        let edges = graph.entry(id.clone()).or_default();
        for edge in value
            .get("dependencies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let child: PackageId = text(edge, "id").parse()?;
            let v: VariantId = text(edge, "variant").parse()?;
            let bounds = resolve::parse_comparisons(text(edge, "version"))?;
            let via = format!("{} -> {child}", request.via);
            edges.insert(text(edge, "role").into(), child.clone());
            if let Some((chosen, current)) = selected.get(&child) {
                if current != &v
                    || resolve::select_release(&[chosen.clone()].into(), &bounds, Some(chosen))
                        .is_none()
                {
                    return Err(format!("conflict via {via} with {chosen} {current}").into());
                }
            } else {
                let entry = pending.entry(child).or_insert_with(|| Request {
                    variant: v.clone(),
                    bounds: vec![],
                    via: via.clone(),
                });
                if entry.variant != v {
                    return Err(format!("variant conflict via {via} and {}", entry.via).into());
                }
                entry.bounds.extend(bounds);
            }
        }
    }
    resolve::validate_dependencies(&roots, &graph)?;
    Ok(selected)
}

fn strings<'a>(v: &'a Value, key: &str) -> Vec<&'a str> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect()
}

fn license(v: &Value) -> Result<LicenseTerms> {
    Ok(LicenseTerms {
        expression: text(v, "expression").into(),
        url: text(v, "url").into(),
        text_sha256: text(v, "text_sha256").parse()?,
        requires_acceptance: v["requires_acceptance"].as_bool().unwrap(),
        redistribution: Redistribution::parse(text(v, "redistribution")).unwrap(),
    })
}

pub(super) fn build(
    project: &Path,
    bundle: &Path,
    runtime: &str,
    version: &str,
    format: &str,
) -> Result<Plan> {
    let project = project::parse(&fs::read(project)?)?;
    let (catalog, snapshot) = catalog(bundle)?;
    let selected = select(&project, &catalog)?;
    let actual = version.parse()?;
    let mut lock = toml::toml! {
        schema_version = 1
        os = (OS)
        arch = (ARCH)
        runtime = (runtime)
        runtime_version = (version)
        format = (format)
        request_sha256 = (project.request_sha256.to_string())
        snapshot = (snapshot.to_string())
    };
    // The account name is an audit label only. Never reuse past approvals.
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" })
        .unwrap_or_else(|_| "store-owner".into());
    let mut nodes = vec![];
    let mut plan = Plan {
        owner: project.id.clone(),
        roots: project
            .requirements
            .iter()
            .map(|r| r.id.to_string())
            .collect(),
        job: None,
        pins: vec![],
        tags: vec![],
        lock: String::new(),
        files: vec![],
        terms: vec![],
        texts: BTreeMap::new(),
        summary: format!("catalog {snapshot}\ntarget {runtime} {version} {format}\n"),
    };
    for (id, (version, v)) in selected {
        let release = &catalog[&(id.clone(), version.clone())];
        plan.pins
            .push((id.clone(), version.clone(), release.digest.clone()));
        let mut chosen = variant(release, &v).unwrap().clone();
        let package = &release.manifest["package"];
        for (field, kind) in [
            ("tasks", "task"),
            ("languages", "language"),
            ("hub_tags", "hub"),
        ] {
            if let Some(values) = package.get(field).and_then(Value::as_array) {
                let source = if kind == "hub" {
                    let sources = chosen["artifacts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|f| {
                            let s = &f["source"];
                            Some(format!(
                                "{}@{}",
                                s.get("repo")?.as_str()?,
                                s.get("revision")?.as_str()?
                            ))
                        })
                        .collect::<BTreeSet<_>>();
                    if sources.len() != 1 {
                        return Err("ambiguous Hub tag source".into());
                    }
                    sources.into_iter().next().unwrap()
                } else {
                    String::new()
                };
                for value in values {
                    plan.tags.push(tags::Tag {
                        package: id.to_string(),
                        kind: kind.into(),
                        value: value.as_str().unwrap().into(),
                        source: source.clone(),
                    });
                }
            }
        }
        let req = &chosen["requirements"];
        let os = strings(req, "os");
        let arch = strings(req, "arch");
        let report = platform::check(
            Some(OS),
            Some(ARCH),
            [platform::Requirements {
                package: &id,
                os: &os,
                arch: &arch,
            }],
        );
        let runtime_status = platform::check_runtime(
            text(req, "runtime"),
            text(req, "runtime_version"),
            Some(platform::Runtime {
                name: runtime,
                version: Some(&actual),
            }),
        )?;
        let format_status = platform::check_format(text(&chosen, "format"), Some(&[format]));
        let status = Status::overall([report.status(), runtime_status, format_status]);
        if status != Status::Compatible {
            return Err(format!(
                "{id} {status:?}: {:?}, runtime {runtime_status:?}, format {format_status:?}",
                report.issues
            )
            .into());
        }
        let kind = if project.requirements.iter().any(|r| r.id == id) {
            "root"
        } else {
            "dependency"
        };
        writeln!(
            plan.summary,
            "{kind} {id} {version} {v} {OS} {ARCH} {status:?}"
        )?;
        let mut licenses = vec![(Scope::Package, license(&release.manifest["license"])?)];
        if let Some(edges) = chosen.get_mut("dependencies") {
            edges
                .as_array_mut()
                .unwrap()
                .sort_by(|a, b| text(a, "role").cmp(text(b, "role")));
        }
        let files = chosen["artifacts"].as_array_mut().unwrap();
        files.sort_by(|a, b| text(a, "path").cmp(text(b, "path")));
        for file in files {
            let path: RelativeFile = text(file, "path").parse()?;
            store::view_path(Path::new(""), "check", &id, &path)?;
            if let Some(extra) = file.get("license") {
                licenses.push((Scope::File(path.clone()), license(extra)?));
            }
            writeln!(
                plan.summary,
                "  {path} {}",
                text(file, "role").escape_debug()
            )?;
            if let Some(origin) = file.get("sha256_origin") {
                let raw = origin.as_str().unwrap();
                let label = crate::draft::HashProvenance::parse(raw)
                    .map(|p| p.display_label())
                    .unwrap_or(raw);
                if label == raw {
                    writeln!(plan.summary, "    sha256 {} ({raw})", text(file, "sha256"))?;
                } else {
                    writeln!(
                        plan.summary,
                        "    sha256 {} ({raw}; {label})",
                        text(file, "sha256")
                    )?;
                }
            }
            plan.files.push(Artifact {
                import_dir: release.name.clone(),
                package: id.clone(),
                path,
                digest: text(file, "sha256").parse()?,
                size: NonZeroU64::try_from(file["size"].as_integer().unwrap() as u64)?,
            });
        }
        for (scope, terms) in licenses {
            if terms.expression == crate::draft::UNKNOWN {
                if !terms.requires_acceptance || terms.redistribution != Redistribution::Unknown {
                    return Err("unknown terms require separate approval".into());
                }
                plan.summary
                    .push_str("UNKNOWN_TERMS: separate approval required\n");
            }
            let dir = bundle.join("terms");
            let mut path = dir.join(format!("{}.txt", terms.text_sha256));
            if scope == Scope::Package && !path.try_exists()? {
                path = dir.join(format!("{}.txt", release.name));
            }
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let body = terms.verified_utf8_text(&bytes)?;
            writeln!(
                plan.summary,
                "  {scope:?} {} {} {:?}\n{}",
                terms.expression.escape_debug(),
                terms.url,
                terms.redistribution,
                body.escape_debug()
            )?;
            plan.texts.insert(terms.text_sha256.clone(), body.into());
            plan.terms.push(ConsentKey {
                user: user.clone(),
                catalog: snapshot.to_string(),
                package: id.clone(),
                version: version.clone(),
                variant: v.clone(),
                scope,
                terms,
            });
        }
        let mut node = toml::toml! {
            id = (id.to_string())
            version = (version.to_string())
            manifest_sha256 = (release.digest.to_string())
            import_dir = (release.name.clone())
        };
        node.insert("license".into(), release.manifest["license"].clone());
        node.insert("variant".into(), chosen);
        nodes.push(Value::Table(node));
    }
    let space = capacity::estimate(
        plan.files.iter().map(|f| (&f.digest, f.size)),
        &Default::default(),
    )?;
    writeln!(
        plan.summary,
        "empty store: {} bytes ({} blobs, {} copies, {} reserve)",
        space.required,
        space.missing_blobs,
        space.view_copies,
        capacity::RESERVE
    )?;
    lock.insert("packages".into(), Value::Array(nodes));
    plan.lock = toml::to_string(&lock)?;
    Ok(plan)
}
