//! Private child process of Heim.exe. Each invocation is one foreground operation.
//! Only a local pipe sees the ephemeral approval image. No owner secret lives here.
use anyhow::{Context, Result, bail, ensure};
use atlify_heim::{App, Home, Join};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

fn target(base: &Path, name: &str) -> Result<Home> {
    let (folder, app) = match name {
        "lytt" => ("Lytt", App::Lytt),
        "lytt-media" => ("Lytt", App::LyttMedia),
        "skriv" => ("Skriv", App::Skriv),
        "ark" => ("Ark", App::Ark),
        _ => bail!("unknown app"),
    };
    let profile = base.join(folder);
    if profile.try_exists()? {
        ensure!(
            profile.symlink_metadata()?.is_dir(),
            "invalid app directory"
        );
    }
    if app == App::LyttMedia {
        let media = profile.join("audio");
        ensure!(
            !media.try_exists()? || media.symlink_metadata()?.is_dir(),
            "invalid media directory"
        );
        return Ok(Home::new(&media, app));
    }
    Ok(Home::new(&profile, app))
}

fn output(data: &str) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{data}")?;
    out.flush()?;
    Ok(())
}

async fn run() -> Result<()> {
    let base = PathBuf::from(env::var_os("LOCALAPPDATA").context("missing profile")?);
    ensure!(base.is_absolute());
    let root = base.join("Atlify/Home");
    let console = Home::new(&root.join("console"), App::Heim);
    let args = env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd] if cmd == "status" => {
            if console.configured() {
                output(&console.dashboard().await?)
            } else {
                output(r#"{"ready":false}"#)
            }
        }
        [cmd, id] if cmd == "revoke" => {
            ensure!(id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()));
            console.revoke_group(id).await?;
            output(r#"{"removed":true}"#)
        }
        [cmd, apps @ ..] if cmd == "join" && apps.len() <= 4 => {
            let locator = root.join("node.txt");
            ensure!(locator.metadata()?.len() <= 256);
            let mut join = Join::from_locator(&fs::read_to_string(locator)?)?;
            if !console.configured() {
                join.add(console, false)?;
            }
            for name in apps {
                join.add(target(&base, name)?, false)?;
            }
            output(
                &json!({"code":join.fingerprint()?, "image":STANDARD.encode(join.png()?)})
                    .to_string(),
            )?;
            loop {
                if join.poll().await? {
                    return output(r#"{"approved":true}"#);
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
        _ => bail!("unknown operation"),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    if run().await.is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        eprintln!("Could not complete the requested Heim operation.");
        std::process::ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_content_apps_can_be_selected() {
        let base = Path::new("sample");
        for name in ["heim", "../other", "Lytt", ""] {
            assert!(target(base, name).is_err());
        }
        let audio = target(base, "lytt-media").unwrap();
        assert_eq!(audio.app(), App::LyttMedia);
        assert_eq!(
            audio.directory,
            base.join("Lytt").join("audio").join("heim")
        );
        for (name, folder) in [("lytt", "Lytt"), ("skriv", "Skriv"), ("ark", "Ark")] {
            let app = target(base, name).unwrap();
            assert_eq!(app.directory, base.join(folder).join("heim"));
            assert_eq!(app.app().as_str(), name);
        }
    }
}
