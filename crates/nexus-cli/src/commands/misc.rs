use crate::context::Context;
use crate::error::Result;
use clap::CommandFactory;
use serde_json::json;

pub fn version(context: &Context) -> Result<i32> {
    if context.json {
        context.write_json(&json!({
            "nexus_version": nexus_ipc::paths::product_version(),
            "protocol": nexus_ipc::PROTOCOL_VERSION,
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "bin_dir": std::env::current_exe().ok().and_then(|path| path.parent().map(std::path::Path::to_path_buf)),
        }))?;
    } else {
        context.write_text(&format!(
            "nexus {}\nprotocol: {}\nplatform: {}\n",
            nexus_ipc::paths::product_version(),
            nexus_ipc::PROTOCOL_VERSION,
            std::env::consts::OS
        ))?;
    }
    Ok(0)
}

pub fn completion(shell: clap_complete::Shell) {
    let mut command = crate::Cli::command();
    clap_complete::generate(shell, &mut command, "nexus", &mut std::io::stdout());
}
