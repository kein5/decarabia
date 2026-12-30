//! Durable downloads. The caller must present a reviewed plan before transfer.
use super::*;
use crate::{
    hub::http,
    resume::{self, ContentRange, Recovery, ResponseAction},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{cell::RefCell, fs::File, io::Seek};

pub(super) struct Download<'a> {
    pub url: &'a str,
    pub size: NonZeroU64,
    pub expected: Option<&'a Sha256Digest>,
    pub gated: bool,
}
pub struct Progress<'a> {
    pub job: &'a str,
    pub received: u64,
    pub total: u64,
}
pub type Observer<'a> = dyn FnMut(Progress<'_>) -> bool + 'a;

pub(super) fn lock(root: &Path, name: &str) -> Result<File> {
    let file = registry::open_lock(root, name)?;
    file.lock()?;
    Ok(file)
}

pub(super) fn recover_inactive(root: &Path, db: &Connection) -> Result<()> {
    let mut stmt = db.prepare(
        "SELECT id FROM jobs WHERE state IN ('queued','verifying','downloading','materializing')",
    )?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        id.parse::<Sha256Digest>()?;
        let path = root.join("locks").join(&id);
        registry::directory(root, path.parent().unwrap(), false)?;
        registry::regular(&path)?;
        let guard = File::options().read(true).write(true).open(path)?;
        if guard.try_lock().is_ok() {
            db.execute("UPDATE jobs SET reserved=0,state='interrupted' WHERE id=? AND state IN ('queued','verifying','downloading','materializing')",[id])?;
        }
    }
    Ok(())
}

pub(super) struct Job {
    pub(super) id: String,
    root: PathBuf,
    db: Connection,
    _guard: File,
}
fn reserve(free: u64, others: u64, need: u64) -> Result<()> {
    if free.saturating_sub(others) < need {
        return Err("NO_SPACE: insufficient unreserved capacity".into());
    }
    Ok(())
}
impl Drop for Job {
    fn drop(&mut self) {
        let _=self.db.execute("UPDATE jobs SET reserved=0,state='interrupted' WHERE id=? AND state IN ('queued','downloading','verifying','materializing')",[&self.id]);
    }
}
impl Job {
    /// Create or resume a job identified by the hash of its immutable inputs.
    pub fn begin(id: &Sha256Digest, packages: &[String]) -> Result<Self> {
        Self::begin_at(store::root()?, id, packages)
    }
    pub(super) fn begin_at(root: PathBuf, id: &Sha256Digest, packages: &[String]) -> Result<Self> {
        let id = id.to_string();
        let mut db = registry::connect(&root)?;
        recover_inactive(&root, &db)?;
        let guard = lock(&root, &id)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let phase: Option<String> = tx
            .query_row("SELECT state FROM jobs WHERE id=?", [&id], |r| r.get(0))
            .optional()?;
        if matches!(phase.as_deref(), None | Some("cancelled" | "installed")) {
            tx.execute("DELETE FROM targets WHERE job=?", [&id])?;
            tx.execute("DELETE FROM checkpoints WHERE job=?", [&id])?;
            tx.execute(
                "INSERT OR REPLACE INTO jobs(id,state,reserved) VALUES(?,'planned',0)",
                [&id],
            )?;
            for name in packages {
                name.parse::<PackageId>()?;
                tx.execute("INSERT INTO targets VALUES(?1,?2,(SELECT generation FROM current WHERE package=?2))",params![id,name])?;
            }
        }
        tx.execute(
            "UPDATE jobs SET state='awaiting_consent',reserved=0 WHERE id=?",
            [&id],
        )?;
        tx.commit()?;
        Ok(Self {
            id,
            db,
            root,
            _guard: guard,
        })
    }
    pub(super) fn record_review(&self, unknown: bool) -> Result<()> {
        let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" })
            .unwrap_or_else(|_| "store-owner".into());
        self.db.execute(
            "INSERT INTO reviews VALUES(?,?,?,unixepoch())",
            params![self.id, user, unknown],
        )?;
        Ok(())
    }
    pub(super) fn materialize(&self) -> Result<()> {
        let previous: Option<String> =
            self.db
                .query_row("SELECT generation FROM jobs WHERE id=?", [&self.id], |r| {
                    r.get(0)
                })?;
        if let Some(name) = previous {
            if name.len() != 32 || !name.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Err("invalid pending generation".into());
            }
            if self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM generations WHERE generation=?)",
                [&name],
                |r| r.get::<_, bool>(0),
            )? {
                return Err("generation already published".into());
            }
            // Only this locked job can own an unpublished generation. Rebuild
            // from verified blobs instead of trusting the abandoned tree.
            for base in ["views", "staging"] {
                let path = self.root.join(base).join(&name);
                if path.try_exists()? {
                    registry::directory(&self.root, &path, false)?;
                    fs::remove_dir_all(path)?;
                }
            }
        }
        self.db.execute("UPDATE jobs SET state='materializing',generation=lower(hex(randomblob(16))) WHERE id=?",[&self.id])?;
        Ok(())
    }
    pub fn queue(&mut self, needed: u64) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let others: i64 = tx.query_row(
            "SELECT coalesce(sum(reserved),0) FROM jobs WHERE id<>?",
            [&self.id],
            |r| r.get(0),
        )?;
        reserve(space::available(&self.root)?, others.try_into()?, needed)?;
        tx.execute(
            "UPDATE jobs SET state='queued',reserved=? WHERE id=?",
            params![i64::try_from(needed)?, self.id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub(super) fn state(&self, phase: &str) -> Result<()> {
        self.db.execute("UPDATE jobs SET state=?1,reserved=CASE WHEN ?1 IN ('cancelled','interrupted','installed') THEN 0 ELSE reserved END WHERE id=?2",params![phase,self.id])?;
        Ok(())
    }
    pub fn cancel(&self) -> Result<()> {
        self.state("cancelled")?;
        self.db
            .execute("DELETE FROM checkpoints WHERE job=?", [&self.id])?;
        let dir = self.root.join("staging").join(&self.id);
        if dir.try_exists()? {
            registry::directory(&self.root, &dir, false)?;
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
    pub fn fetch(&self, file: &Download, progress: &mut Observer) -> Result<Sha256Digest> {
        self.fetch_with(file, progress, http::connection)
    }
    pub(super) fn fetch_with(
        &self,
        file: &Download,
        progress: &mut Observer,
        connect: impl Fn(&str) -> Result<curl::easy::Easy>,
    ) -> Result<Sha256Digest> {
        let status: String =
            self.db
                .query_row("SELECT state FROM jobs WHERE id=?", [&self.id], |r| {
                    r.get(0)
                })?;
        if !matches!(status.as_str(), "queued" | "verifying" | "downloading") {
            return Err("job not queued".into());
        }
        self.state("downloading")?;
        self.download_with(file, progress, connect).map_err(|e| {
            if e.to_string() == "CANCELLED" {
                let _ = self.cancel();
            } else {
                let _ = self.state("interrupted");
            }
            if registry::disk_full(e.as_ref()) {
                "NO_SPACE".into()
            } else {
                e
            }
        })
    }
    fn download_with(
        &self,
        file: &Download,
        progress: &mut Observer,
        connect: impl Fn(&str) -> Result<curl::easy::Easy>,
    ) -> Result<Sha256Digest> {
        http::host(file.url)?;
        let size = file.size;
        if file.url.contains('?') {
            return Err("fixed sources cannot contain query credentials".into());
        }
        let key = Sha256Digest::from_bytes(
            format!("{} {} {:?}", file.url, size, file.expected).as_bytes(),
        );
        let _guard = lock(
            &self.root,
            &format!("blob-{}", file.expected.unwrap_or(&key)),
        )?;
        let part = store::partial_path(&self.root, &self.id, &key)?;
        registry::directory(&self.root, part.parent().unwrap(), true)?;
        self.db.execute(
            "INSERT OR IGNORE INTO checkpoints(job,source,size,digest,n) VALUES(?,?,?,?,0)",
            params![
                self.id,
                file.url,
                i64::try_from(size.get())?,
                file.expected.map(ToString::to_string)
            ],
        )?;
        let (n, tag, pin): (i64, Option<String>, Option<String>) = self.db.query_row(
            "SELECT n,etag,digest FROM checkpoints WHERE job=? AND source=? AND size=?",
            params![self.id, file.url, i64::try_from(size.get())?],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let expected = pin.as_deref().map(str::parse::<Sha256Digest>).transpose()?;
        if file.expected.is_some() && expected.as_ref() != file.expected {
            return Err("checkpoint pin mismatch".into());
        }
        if let Some(d) = &expected {
            let path = store::blob_path(&self.root, d);
            if path.try_exists()? {
                if d.verify_artifact(registry::open(&self.root, &path)?, size)? {
                    return Ok(d.clone());
                }
                return Err("INTEGRITY_MISMATCH: corrupt CAS".into());
            }
        }
        if part.try_exists()? {
            registry::regular(&part)?;
        }
        let mut out = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&part)?;
        let mut checkpoint = |count: u64, tag: Option<&str>| -> Result<()> {
            let other: i64 = self.db.query_row(
                "SELECT coalesce(sum(reserved),0) FROM jobs WHERE id<>?",
                [&self.id],
                |r| r.get(0),
            )?;
            reserve(
                space::available(&self.root)?,
                other.try_into()?,
                crate::capacity::RESERVE,
            )?;

            self.db.execute(
                "UPDATE checkpoints SET n=?,etag=? WHERE job=? AND source=?",
                params![i64::try_from(count)?, tag, self.id, file.url],
            )?;
            Ok(())
        };
        receive_with(
            file,
            &mut out,
            n.try_into()?,
            tag,
            &mut checkpoint,
            &mut |received| {
                progress(Progress {
                    job: &self.id,
                    received,
                    total: size.get(),
                })
            },
            connect,
        )?;
        if !progress(Progress {
            job: &self.id,
            received: size.get(),
            total: size.get(),
        }) {
            return Err("CANCELLED".into());
        }
        self.state("verifying")?;
        out.rewind()?;
        let mut hash = Sha256::new();
        let mut buf = [0u8; 65536];
        let mut length = 0;
        loop {
            let n = std::io::Read::read(&mut out, &mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            length += n as u64;
        }
        let digest = Sha256Digest::from_hash(hash.finalize());
        drop(out);
        if length != size.get() || expected.as_ref().is_some_and(|d| d != &digest) {
            fs::rename(&part, part.with_extension("bad"))?;
            checkpoint(0, None)?;
            return Err("INTEGRITY_MISMATCH".into());
        }
        self.db.execute(
            "UPDATE checkpoints SET digest=? WHERE job=? AND source=?",
            params![digest.to_string(), self.id, file.url],
        )?;
        let _extra = if file.expected.is_none() {
            Some(lock(&self.root, &format!("blob-{digest}"))?)
        } else {
            None
        };
        let path = store::blob_path(&self.root, &digest);
        registry::directory(&self.root, path.parent().unwrap(), true)?;
        if path.try_exists()? {
            if !digest.verify_artifact(registry::open(&self.root, &path)?, size)? {
                return Err("INTEGRITY_MISMATCH".into());
            }
            fs::remove_file(&part)?;
        } else {
            fs::rename(&part, &path)?;
            registry::sync_directory(path.parent().unwrap())?;
        }
        Ok(digest)
    }
}

#[derive(Default)]
struct Headers {
    status: u32,
    location: Option<String>,
    etag: Option<String>,
    range: Option<ContentRange>,
    encoded: bool,
    limit: String,
    rate_limited: bool,
}
impl Headers {
    fn parse(&mut self, line: &[u8]) {
        if line.starts_with(b"HTTP/") {
            *self = Self::default();
            self.status = String::from_utf8_lossy(line)
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        }
        if let Some(v) = http::header(line, "location") {
            self.location = Some(v.into())
        }
        if let Some(v) = http::header(line, "etag") {
            self.etag = Some(v.into())
        }
        if let Some(v) = http::header(line, "content-range") {
            self.range = ContentRange::parse(v)
        }
        if let Some(v) = http::header(line, "content-encoding") {
            self.encoded = !v.eq_ignore_ascii_case("identity")
        }
        for name in [
            "RateLimit",
            "Retry-After",
            "X-RateLimit-Remaining",
            "X-RateLimit-Reset",
        ] {
            if let Some(v) = http::header(line, name) {
                if (name == "X-RateLimit-Remaining" && v == "0") || name == "Retry-After" {
                    self.rate_limited = true;
                }
                self.limit.push_str(&format!(" {name} {v:?}"))
            }
        }
    }
}

pub(crate) fn redirect(origin: &str, from: &str, location: &str) -> Result<String> {
    let next = if location.starts_with('/') && !location.starts_with("//") {
        format!("https://{}{location}", http::host(from)?)
    } else {
        location.to_owned()
    };
    let h = http::host(&next)?;
    let source = http::host(origin)?;
    let allowed_cdn = match source {
        "huggingface.co" => matches!(
            h,
            "us.aws.cdn.hf.co"
                | "cdn-lfs.hf.co"
                | "cas-bridge.xethub.hf.co"
                | "cdn-lfs-us-1.hf.co"
                | "cdn-lfs-eu-1.hf.co"
                | "eu.aws.cdn.hf.co"
        ),
        "github.com" | "api.github.com" => matches!(
            h,
            "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
        ),
        _ => false,
    };
    if h != source && !allowed_cdn {
        return Err("unexpected redirect host".into());
    }
    Ok(next)
}
type Checkpoint<'a> = dyn FnMut(u64, Option<&str>) -> Result<()> + 'a;

fn receive_with(
    file: &Download,
    out: &mut File,
    mut n: u64,
    mut tag: Option<String>,
    save: &mut Checkpoint,
    progress: &mut dyn FnMut(u64) -> bool,
    connect: impl Fn(&str) -> Result<curl::easy::Easy>,
) -> Result<()> {
    let mut retry = 0;
    let mut restarted = false;
    let mut renewed = false;
    let total = file.size.get();
    'request: loop {
        if !progress(n) {
            return Err("CANCELLED".into());
        }
        let action = resume::prepare_partial(out, file.size, n, tag.as_deref().map(str::as_bytes))?;
        if action == Recovery::Verify {
            return Ok(());
        }
        let mut url = file.url.to_owned();
        for hop in 0..6 {
            let mut easy = connect(&url)?;
            let mut headers = curl::easy::List::new();
            headers.append("Accept-Encoding: identity")?;
            if let Recovery::Resume { offset, if_range } = action {
                headers.append(&format!("Range: bytes={offset}-"))?;
                headers.append(&format!("If-Range: {}", std::str::from_utf8(if_range)?))?;
            }
            if file.gated && http::host(&url)? == "huggingface.co" {
                let token =
                    std::env::var("HF_TOKEN").map_err(|_| "Hub approval and HF_TOKEN required")?;
                if !token.starts_with("hf_")
                    || !token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return Err("invalid HF_TOKEN".into());
                }
                headers.append(&format!("Authorization: Bearer {token}"))?;
            }
            easy.http_headers(headers)?;
            let response = RefCell::new(Headers::default());
            let mut received = 0u64;
            let mut last = 0;
            let mut failure = None;
            let completed = {
                let mut t = easy.transfer();
                t.header_function(|line| {
                    response.borrow_mut().parse(line);
                    true
                })?;
                t.write_function(|chunk| {
                    let r = response.borrow();
                    if !matches!(r.status, 200 | 206) {
                        return Ok(chunk.len());
                    }
                    let step = (|| -> Result<()> {
                        if r.encoded {
                            return Err("unexpected content encoding".into());
                        }
                        if received == 0 && r.status == 200 {
                            save(0, None)?;
                            out.set_len(0)?;
                            out.rewind()?;
                        }
                        let base = if r.status == 206 { n } else { 0 };
                        if r.status == 206 && !matches!(action, Recovery::Resume { .. }) {
                            return Err("unsolicited partial response".into());
                        }
                        if r.status == 206
                            && (r.etag.as_deref() != tag.as_deref()
                                || r.range
                                    .is_none_or(|range| range.start != n || range.total != total))
                        {
                            return Ok(());
                        }
                        if base + received + chunk.len() as u64 > total {
                            return Err("response exceeds expected length".into());
                        }
                        if !progress(base + received) {
                            return Err("CANCELLED".into());
                        }
                        out.write_all(chunk)?;
                        received += chunk.len() as u64;
                        if r.status == 200 && received - last >= 1024 * 1024 {
                            out.sync_data()?;
                            save(received, r.etag.as_deref())?;
                            last = received;
                        }
                        Ok(())
                    })();
                    if let Err(e) = step {
                        failure = Some(e);
                        return Ok(0);
                    }
                    Ok(chunk.len())
                })?;
                t.perform()
            };
            if let Some(e) = failure {
                return Err(e);
            }
            if let Some(message) = completed.as_ref().err().and_then(http::certificate_error) {
                return Err(message.into());
            }
            let r = response.into_inner();
            match r.status {
                301 | 302 | 303 | 307 | 308 => {
                    url = redirect(
                        file.url,
                        &url,
                        r.location.as_deref().ok_or("missing Location")?,
                    )?;
                    continue;
                }
                401 | 403 if hop > 0 && !renewed && http::host(&url)? != http::host(file.url)? => {
                    renewed = true;
                    continue 'request;
                }
                403 if r.rate_limited => {
                    return Err(format!("RATE_LIMITED 403{}", r.limit).into());
                }
                401 | 403 if file.gated => {
                    return Err("access denied: check Hub approval and HF_TOKEN".into());
                }
                401 | 403 => return Err(format!("access denied: HTTP {}", r.status).into()),
                429 => return Err(format!("RATE_LIMITED 429{}", r.limit).into()),
                200 | 206 | 416 | 0 => {}
                code => return Err(format!("HTTP {code}").into()),
            }
            if completed.is_err() || r.status == 0 || (r.status == 200 && received < total) {
                if r.status == 200 && received > 0 {
                    out.sync_all()?;
                    n = received;
                    tag = r.etag;
                    save(n, tag.as_deref())?;
                }
                let delay = resume::disconnect_retry_delay(retry).ok_or("interrupted")?;
                retry += 1;
                std::thread::sleep(delay);
                continue 'request;
            }
            if r.status == 200 && received == total {
                out.sync_all()?;
                save(total, r.etag.as_deref())?;
                return Ok(());
            }
            match action.response_action(
                file.size,
                r.status as u16,
                r.etag.as_deref().map(str::as_bytes),
                r.range,
                received,
            ) {
                ResponseAction::Append => {
                    n += received;
                    out.sync_all()?;
                    save(n, tag.as_deref())?;
                    continue 'request;
                }
                ResponseAction::RetryFull if !restarted => {
                    restarted = true;
                    n = 0;
                    tag = None;
                    save(0, None)?;
                    continue 'request;
                }
                _ => return Err("invalid range response".into()),
            }
        }
        return Err("too many redirects".into());
    }
}

#[test]
fn reservation_and_redirects() {
    assert!(reserve(100, 40, 61).is_err());
    assert!(reserve(100, 40, 60).is_ok());
    let u = "https://huggingface.co/r/resolve/main/file";
    assert!(redirect(u, u, "https://untrusted.example/").is_err());
    assert!(redirect(u, u, "https://us.aws.cdn.hf.co/f").is_ok());
    let gh = "https://github.com/org/repo/releases/download/v1.0.0/model.onnx";
    assert!(
        redirect(
            gh,
            gh,
            "https://release-assets.githubusercontent.com/blob?sig=abc"
        )
        .is_ok()
    );
    assert!(redirect(gh, gh, "https://objects.githubusercontent.com/blob?sig=abc").is_ok());
    assert!(redirect(gh, gh, "https://us.aws.cdn.hf.co/f").is_err());
    assert!(redirect(gh, gh, "https://untrusted.example/blob").is_err());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };
    #[cfg(target_os = "linux")]
    #[test]
    fn unreadable_ca_stops_terms_and_download_before_retry() -> Result<()> {
        if !curl::Version::get()
            .ssl_version()
            .is_some_and(|s| s.starts_with("OpenSSL/"))
        {
            return Ok(());
        }
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let attempts = std::cell::Cell::new(0);
        let connect = |_: &str| -> Result<curl::easy::Easy> {
            attempts.set(attempts.get() + 1);
            let mut easy = curl::easy::Easy::new();
            easy.proxy("")?;
            easy.url(&format!("https://{}/", listener.local_addr()?))?;
            easy.cainfo("/dev/null/private-ca.pem")?;
            easy.timeout(std::time::Duration::from_secs(2))?;
            Ok(easy)
        };
        let asset = crate::github::ReleaseAsset {
            id: 1,
            name: "TERMS.txt".into(),
            size: 6,
            digest: None,
        };
        let terms = crate::github::fetch_terms_with("demo/repo", "v1", &asset, connect)
            .unwrap_err()
            .to_string();
        let path = std::env::temp_dir().join(format!("deca-ca-{}", std::process::id()));
        let mut out = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        fs::remove_file(path)?;
        out.write_all(b"abcd")?;
        let file = Download {
            url: "https://example.org/file",
            size: 6.try_into()?,
            expected: None,
            gated: false,
        };
        let error = receive_with(
            &file,
            &mut out,
            4,
            Some("\"a\"".into()),
            &mut |_, _| panic!("unexpected checkpoint"),
            &mut |_| true,
            connect,
        )
        .unwrap_err()
        .to_string();
        let expected = "Could not load CA certificates. Check that the system CA bundle is installed and readable.";
        assert_eq!(
            (terms.as_str(), error.as_str(), attempts.get()),
            (expected, expected, 2)
        );
        out.rewind()?;
        assert_eq!(std::io::read_to_string(out)?, "abcd");
        Ok(())
    }

    fn simulate(name: &str, n: u64, responses: Vec<&'static str>) -> Vec<String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let mut requests = vec![];
            for reply in responses {
                let (mut conn, _) = listener.accept().unwrap();
                let mut input = String::new();
                for line in BufReader::new(&conn).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    input += &line;
                }
                requests.push(input);
                conn.write_all(reply.as_bytes()).unwrap();
            }
            requests
        });
        let path = std::env::temp_dir().join(format!("deca-{name}-{}", std::process::id()));
        let mut out = File::create_new(&path).unwrap();
        out.write_all(b"abcd").unwrap();
        let f = Download {
            url: "https://huggingface.co/file",
            size: 6.try_into().unwrap(),
            expected: None,
            gated: false,
        };
        receive_with(
            &f,
            &mut out,
            n,
            Some("\"a\"".into()),
            &mut |_, _| Ok(()),
            &mut |_| true,
            |_| {
                let mut e = curl::easy::Easy::new();
                e.proxy("")?;
                e.url(&format!("http://{addr}/"))?;
                Ok(e)
            },
        )
        .unwrap();
        drop(out);
        assert_eq!(fs::read(&path).unwrap(), b"abcdef");
        fs::remove_file(path).unwrap();
        server.join().unwrap()
    }
    const FULL: &str = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nETag: \"a\"\r\n\r\nabcdef";
    const TAIL: &str = "HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\nContent-Range: bytes 4-5/6\r\nETag: \"a\"\r\n\r\nef";
    #[test]
    fn restart_and_replacement() {
        simulate("replace", 4, vec![FULL]);
        for (name, reply) in [
            ("416", "HTTP/1.1 416 Invalid\r\nContent-Length: 0\r\n\r\n"),
            (
                "changed",
                "HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\nContent-Range: bytes 4-5/6\r\nETag: \"b\"\r\n\r\nxx",
            ),
        ] {
            let req = simulate(name, 4, vec![reply, FULL]);
            assert!(!req[1].contains("Range:"));
        }
    }
    #[test]
    fn disconnect_and_expired_location() {
        let req = simulate(
            "disconnect",
            0,
            vec![
                "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nETag: \"a\"\r\n\r\nabcd",
                TAIL,
            ],
        );
        assert!(req[1].contains("Range: bytes=4-"));
        let redirect = "HTTP/1.1 302 Found\r\nLocation: https://us.aws.cdn.hf.co/data\r\nContent-Length: 0\r\n\r\n";
        let req = simulate(
            "renew",
            4,
            vec![
                redirect,
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
                redirect,
                TAIL,
            ],
        );
        assert!(req.iter().all(|r| r.contains("If-Range: \"a\"")));
    }

    #[cfg(any(unix, windows))]
    #[test]
    #[cfg_attr(windows, ignore = "requires permission to create symbolic links")]
    fn resume_rejects_a_dangling_partial_link() -> Result<()> {
        #[cfg(unix)]
        use std::os::unix::fs::symlink;
        #[cfg(windows)]
        use std::os::windows::fs::symlink_file as symlink;

        let root = std::env::temp_dir().join(format!("deca-part-link-{}", std::process::id()));
        fs::create_dir(&root)?;
        let digest = Sha256Digest::from_bytes(b"abcdef");
        let file = Download {
            url: "https://test.invalid/weights",
            size: 6.try_into()?,
            expected: Some(&digest),
            gated: false,
        };
        let mut job = Job::begin_at(root.clone(), &digest, &[])?;
        job.queue(file.size.get())?;
        let first = job
            .fetch_with(&file, &mut |_| true, |_| Err("offline".into()))
            .unwrap_err();
        assert_eq!(first.to_string(), "offline");
        let dir = root.join("staging").join(&job.id);
        let part = fs::read_dir(&dir)?.next().unwrap()?.path();
        fs::remove_file(&part)?;
        symlink("retired", &part)?;

        job.queue(file.size.get())?;
        let error = job
            .fetch_with(&file, &mut |_| true, |_| panic!("unexpected connection"))
            .unwrap_err()
            .to_string();
        assert!(error.contains(&part.display().to_string()), "{error}");
        assert_eq!(fs::read_link(&part)?, Path::new("retired"));
        for path in [dir.join("retired"), store::blob_path(&root, &digest)] {
            assert_eq!(
                fs::symlink_metadata(path).unwrap_err().kind(),
                std::io::ErrorKind::NotFound
            );
        }
        drop(job);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn resume_after_process_exit() -> Result<()> {
        const CHILD_ROOT: &str = "DECARABIA_EXIT_TEST_ROOT";
        const MIB: usize = 1024 * 1024;
        let child_root = std::env::var_os(CHILD_ROOT);
        let interrupt = child_root.is_some();
        let root = if let Some(path) = child_root {
            PathBuf::from(path)
        } else {
            let path = std::env::temp_dir().join(format!("deca-exit-{}", std::process::id()));
            fs::create_dir(&path)?;
            let status = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "offline::transfer::tests::resume_after_process_exit",
                ])
                .env(CHILD_ROOT, &path)
                .status()?;
            assert_eq!(status.code(), Some(42));
            path
        };

        let bytes: Vec<u8> = (0..2 * MIB).map(|i| (i % 251) as u8).collect();
        let digest = Sha256Digest::from_bytes(&bytes);
        let blob = store::blob_path(&root, &digest);
        assert!(!blob.try_exists()?);
        let file = Download {
            url: "https://test.invalid/weights",
            size: NonZeroU64::new(bytes.len() as u64).unwrap(),
            expected: Some(&digest),
            gated: false,
        };
        let mut job = Job::begin_at(root.clone(), &digest, &[])?;
        job.queue(crate::capacity::RESERVE + file.size.get())?;
        let offset = if interrupt {
            0
        } else {
            let saved: i64 = job.db.query_row(
                "SELECT n FROM checkpoints WHERE job=? AND source=?",
                params![job.id, file.url],
                |row| row.get(0),
            )?;
            let saved = usize::try_from(saved)?;
            assert!((MIB..bytes.len()).contains(&saved));
            saved
        };

        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let total = bytes.len();
        let body = bytes[offset..].to_vec();
        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            drop(listener);
            let headers: Vec<_> = BufReader::new(&conn)
                .lines()
                .map(|line| line.unwrap())
                .take_while(|line| !line.is_empty())
                .collect();
            let status = if interrupt {
                "200 OK".to_string()
            } else {
                format!(
                    "206 Partial Content\r\nContent-Range: bytes {offset}-{}/{total}",
                    total - 1
                )
            };
            write!(
                conn,
                "HTTP/1.1 {status}\r\nETag: \"pin\"\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .unwrap();
            // The child may exit before the server finishes writing.
            let _ = conn.write_all(&body);
            headers
        });
        let result = job.fetch_with(
            &file,
            &mut |p| {
                if interrupt && (MIB as u64..p.total).contains(&p.received) {
                    std::process::exit(42);
                }
                true
            },
            |_| {
                let mut e = curl::easy::Easy::new();
                e.proxy("")?;
                e.url(&format!("http://{addr}/"))?;
                e.timeout(std::time::Duration::from_secs(10))?;
                Ok(e)
            },
        )?;
        assert!(!interrupt, "transfer completed without interruption");
        let headers = server.join().unwrap();
        assert!(headers.contains(&format!("Range: bytes={offset}-")));
        assert!(headers.iter().any(|line| line == "If-Range: \"pin\""));
        assert_eq!(result, digest);
        assert!(fs::read(blob)? == bytes);
        eprintln!(
            "resumed at {offset}/{total} bytes and verified CAS in {}",
            root.display()
        );
        drop(job);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn github_release_range_resume_and_signed_url_expiry() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let gh_redirect = "HTTP/1.1 302 Found\r\nLocation: https://release-assets.githubusercontent.com/asset/1?sig=EXPIRED_TOKEN\r\nContent-Length: 0\r\n\r\n";
        let responses = vec![
            gh_redirect,
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
            gh_redirect,
            TAIL,
        ];
        let server = thread::spawn(move || {
            let mut requests = vec![];
            for reply in responses {
                let (mut conn, _) = listener.accept().unwrap();
                let mut input = String::new();
                for line in BufReader::new(&conn).lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    input += &line;
                }
                requests.push(input);
                conn.write_all(reply.as_bytes()).unwrap();
            }
            requests
        });
        let path = std::env::temp_dir().join(format!("deca-gh-renew-{}", std::process::id()));
        let mut out = File::create_new(&path).unwrap();
        out.write_all(b"abcd").unwrap();
        let f = Download {
            url: "https://github.com/org/repo/releases/download/v1.0.0/model.onnx",
            size: 6.try_into().unwrap(),
            expected: None,
            gated: false,
        };
        receive_with(
            &f,
            &mut out,
            4,
            Some("\"a\"".into()),
            &mut |_, _| Ok(()),
            &mut |_| true,
            |_| {
                let mut e = curl::easy::Easy::new();
                e.proxy("")?;
                e.url(&format!("http://{addr}/"))?;
                Ok(e)
            },
        )
        .unwrap();
        drop(out);
        assert_eq!(fs::read(&path).unwrap(), b"abcdef");
        fs::remove_file(path).unwrap();
        let reqs = server.join().unwrap();
        assert_eq!(reqs.len(), 4);
        assert!(reqs.iter().all(|r| r.contains("Range: bytes=4-")));
        assert!(reqs.iter().all(|r| r.contains("If-Range: \"a\"")));
    }
}

#[test]
fn concurrent_recovery_publishes_one_blob() {
    let root = std::env::temp_dir().join(format!("deca-jobs-{}", std::process::id()));
    let input = b"finished before crash";
    let digest = Sha256Digest::from_bytes(input);
    let size = NonZeroU64::new(input.len() as u64).unwrap();
    let url = "https://test.invalid/weights";
    let key = Sha256Digest::from_bytes(format!("{} {} {:?}", url, size, Some(&digest)).as_bytes());
    for which in [0, 1] {
        let id = Sha256Digest::from_bytes(&[which]);
        let mut job = Job::begin_at(root.clone(), &id, &[]).unwrap();
        assert!(job.queue(i64::MAX as u64).is_err());
        job.queue(crate::capacity::RESERVE).unwrap();
        let path = store::partial_path(&root, &job.id, &key).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, input).unwrap();
        job.db
            .execute(
                "INSERT INTO checkpoints(job,source,size,digest,n) VALUES(?1,?2,?3,?4,?3)",
                params![job.id, url, input.len() as i64, digest.to_string()],
            )
            .unwrap();
    }
    std::thread::scope(|scope| {
        for which in [0, 1] {
            let (root, digest) = (root.clone(), digest.clone());
            scope.spawn(move || {
                let id = Sha256Digest::from_bytes(&[which]);
                let mut job = Job::begin_at(root, &id, &[]).unwrap();
                job.queue(crate::capacity::RESERVE).unwrap();
                let file = Download {
                    url,
                    size,
                    expected: Some(&digest),
                    gated: false,
                };
                assert_eq!(job.fetch(&file, &mut |_| true).unwrap(), digest);
            });
        }
    });
    let blob = store::blob_path(&root, &digest);
    assert_eq!(fs::read(&blob).unwrap(), input);
    assert_eq!(fs::read_dir(blob.parent().unwrap()).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}
