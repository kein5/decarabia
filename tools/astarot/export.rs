use astarot_model_catalog::models;

mod quote;
use quote::quoted;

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

    println!("catalog_version = {}", quoted(&version));
    println!("target = {}", quoted(model.target));
    println!("model_id = {}", quoted(model.id));
    println!("name = {}", quoted(model.name));
    println!("provider = {}", quoted(model.provider));
    println!("notice = {}", quoted(model.notice));
    println!("license = {}", quoted(model.license));
    let urls: Vec<_> = model.licenses.iter().map(|url| quoted(url)).collect();
    println!("license_urls = [{}]", urls.join(", "));
    println!("\n[package]");
    println!("id = {}", quoted(&format!("astarot/{}", model.id)));
    println!("tasks = [\"voice-activity-detection\"]");
    println!("\n[[variants]]");
    println!("id = \"vad-f32\"");
    println!("format = \"gguf\"");
    println!("precision = \"fp32\"");
    println!("\n[[variants.artifacts]]");
    println!("role = \"weights\"");
    println!("path = {}", quoted(file.filename));
    println!("size = {}", file.size);
    println!("sha256 = {}", quoted(file.sha256));
    println!("\n[variants.artifacts.source]");
    println!("kind = \"huggingface\"");
    println!("repo = {}", quoted(model.repo));
    println!("revision = {}", quoted(model.revision));
    println!("file = {}", quoted(file.filename));
    Ok(())
}
