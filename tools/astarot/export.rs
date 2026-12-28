use astarot_model_catalog::models;

fn main() -> Result<(), &'static str> {
    let version = std::env::args().nth(1).ok_or("missing catalog version")?;
    let mut matches = models().filter(|model| model.id == "silero-vad-v62");
    let model = matches.next().ok_or("missing silero-vad-v62")?;
    if matches.next().is_some() || model.target != "vad" {
        return Err("expected one silero-vad-v62 VAD entry");
    }
    let [file] = model.artifacts else {
        return Err("expected exactly one artifact");
    };
    if file.role != "model" || file.remote.is_some() || !file.filename.ends_with("-F32.gguf") {
        return Err("expected one F32 GGUF model from the pinned repository");
    }

    println!("catalog_version = {version:?}");
    println!("target = {:?}", model.target);
    println!("model_id = {:?}", model.id);
    println!("name = {:?}", model.name);
    println!("provider = {:?}", model.provider);
    println!("notice = {:?}", model.notice);
    println!("license = {:?}", model.license);
    println!("license_urls = {:?}", model.licenses);
    println!("\n[package]");
    println!("id = \"astarot/{}\"", model.id);
    println!("tasks = [\"voice-activity-detection\"]");
    println!("\n[[variants]]");
    println!("id = \"vad-f32\"");
    println!("format = \"gguf\"");
    println!("precision = \"fp32\"");
    println!("\n[[variants.artifacts]]");
    println!("role = \"weights\"");
    println!("path = {:?}", file.filename);
    println!("size = {}", file.size);
    println!("sha256 = {:?}", file.sha256);
    println!("\n[variants.artifacts.source]");
    println!("kind = \"huggingface\"");
    println!("repo = {:?}", model.repo);
    println!("revision = {:?}", model.revision);
    println!("file = {:?}", file.filename);
    Ok(())
}
