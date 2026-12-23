//! Installs a mod from a link to its `mod.json`: that file and the ones it
//! names, from the same place.

use std::path::Path;
use std::time::Duration;

use reqwest::Url;

use super::{MAX_FILE, Manifest, SOURCE_FILE, check, load, plain_name};

const TIMEOUT: Duration = Duration::from_secs(30);

/// A mod to install: where its `mod.json` is, and the folder it goes in.
#[derive(Debug)]
pub struct Link {
    url: Url,
    id: String,
}

/// Mods come over HTTPS; tests serve theirs on this machine.
fn allowed(url: &Url) -> bool {
    url.scheme() == "https" || cfg!(test) && url.host_str() == Some("127.0.0.1")
}

impl Link {
    /// Reads a pasted link. GitHub's page for the file or its folder stands
    /// for the file itself.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut url = Url::parse(text.trim()).map_err(|_| "This is not a link".to_owned())?;
        if !allowed(&url) {
            return Err("The link must start with https://".into());
        }
        url.set_query(None);
        url.set_fragment(None);
        let mut path: Vec<String> = url
            .path_segments()
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect();
        if url.host_str() == Some("github.com")
            && path.len() > 4
            && matches!(path[2].as_str(), "blob" | "tree")
        {
            path.remove(2);
            if path.last().is_none_or(|last| last != "mod.json") {
                path.push("mod.json".into());
            }
            url = Url::parse(&format!(
                "https://raw.githubusercontent.com/{}",
                path.join("/")
            ))
            .map_err(|error| error.to_string())?;
        }
        let [.., id, file] = path.as_slice() else {
            return Err("The link must end in a mod's folder and mod.json".into());
        };
        let named = !id.starts_with('.')
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        if file != "mod.json" || !named {
            return Err("The link must end in a mod's folder and mod.json".into());
        }
        let id = id.clone();
        Ok(Self { url, id })
    }

    fn file(&self, name: &str) -> Url {
        let mut url = self.url.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop().push(name);
        }
        url
    }
}

async fn download(http: &reqwest::Client, url: Url, name: &str) -> Result<Vec<u8>, String> {
    let fail = |error: reqwest::Error| format!("{name}: {}", error.without_url());
    let mut response = http.get(url).timeout(TIMEOUT).send().await.map_err(fail)?;
    if !allowed(response.url()) {
        return Err(format!("{name}: sent on to an address without https"));
    }
    if !response.status().is_success() {
        return Err(format!("{name}: the server answered {}", response.status()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(fail)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MAX_FILE {
            return Err(format!("{name}: larger than {} KB", MAX_FILE / 1024));
        }
    }
    Ok(bytes)
}

/// Installs the mod at `link` in `dir`, over an earlier install from the same
/// link. The new files are read back as a mod before they take its place.
/// Gives the mod's name.
pub async fn install(http: &reqwest::Client, dir: &Path, link: &Link) -> Result<String, String> {
    let manifest = download(http, link.url.clone(), "mod.json").await?;
    let parsed: Manifest =
        serde_json::from_slice(&manifest).map_err(|error| format!("mod.json: {error}"))?;
    check(&parsed)?;
    let mut files = vec![("mod.json".to_owned(), manifest)];
    for name in parsed.files() {
        plain_name(name)?;
        files.push((
            name.to_owned(),
            download(http, link.file(name), name).await?,
        ));
    }
    files.push((SOURCE_FILE.to_owned(), link.url.as_str().into()));

    let target = dir.join(&link.id);
    if target.exists()
        && std::fs::read_to_string(target.join(SOURCE_FILE))
            .ok()
            .as_deref()
            != Some(link.url.as_str())
    {
        return Err(format!(
            "The mods folder already has another mod named {}",
            link.id
        ));
    }
    // Names that start with a dot are not mods, so a half-written one is
    // never listed.
    let (part, old) = (
        dir.join(format!(".new-{}", link.id)),
        dir.join(format!(".old-{}", link.id)),
    );
    let place = || -> std::io::Result<Result<(), String>> {
        for left in [&part, &old] {
            if left.exists() {
                std::fs::remove_dir_all(left)?;
            }
        }
        std::fs::create_dir_all(&part)?;
        for (name, bytes) in &files {
            std::fs::write(part.join(name), bytes)?;
        }
        if let Err(error) = load(&part) {
            std::fs::remove_dir_all(&part)?;
            return Ok(Err(error));
        }
        let replaces = target.exists();
        if replaces {
            std::fs::rename(&target, &old)?;
        }
        if let Err(error) = std::fs::rename(&part, &target) {
            if replaces {
                std::fs::rename(&old, &target)?;
            }
            return Err(error);
        }
        if replaces {
            std::fs::remove_dir_all(&old)?;
        }
        Ok(Ok(()))
    };
    place().map_err(|error| error.to_string())??;
    Ok(parsed.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn a_link_names_the_file_and_its_folder() {
        for (text, url, id) in [
            (
                " https://example.com/mods/drift/mod.json?x=1#y ",
                "https://example.com/mods/drift/mod.json",
                "drift",
            ),
            (
                "https://github.com/me/mods/blob/main/drift/mod.json",
                "https://raw.githubusercontent.com/me/mods/main/drift/mod.json",
                "drift",
            ),
            (
                "https://github.com/me/mods/tree/main/drift/",
                "https://raw.githubusercontent.com/me/mods/main/drift/mod.json",
                "drift",
            ),
        ] {
            let link = Link::parse(text).unwrap();
            assert_eq!((link.url.as_str(), link.id.as_str()), (url, id));
        }
        let link = Link::parse("https://example.com/drift/mod.json").unwrap();
        assert_eq!(
            link.file("a?b.frag").as_str(),
            "https://example.com/drift/a%3Fb.frag"
        );
        for text in [
            "drift",
            "http://example.com/drift/mod.json",
            "file:///c:/drift/mod.json",
            "https://example.com/mod.json",
            "https://example.com/drift/other.json",
            "https://example.com/.hidden/mod.json",
            "https://example.com/a%2F..%2Fb/mod.json",
            "https://github.com/me/mods",
        ] {
            assert!(Link::parse(text).is_err(), "{text}");
        }
    }

    /// Serves `files` by path until the test ends; gives its address.
    async fn serve(files: HashMap<&'static str, String>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut head = vec![0u8; 4096];
                let n = socket.read(&mut head).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&head[..n]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or_default();
                let (status, body) = match files.get(path) {
                    Some(body) => ("200 OK", body.as_str()),
                    None => ("404 Not Found", ""),
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        address
    }

    #[tokio::test]
    async fn a_link_installs_updates_and_never_replaces_another_mod() {
        let manifest = |name: &str, shader: &str| {
            format!(r#"{{"api": 1, "name": "{name}", "backdrop": {{"shader": "{shader}"}}}}"#)
        };
        let good = serve(HashMap::from([
            ("/drift/mod.json", manifest("Drift", "a.frag")),
            ("/drift/a.frag", "void main() {}".into()),
            ("/lost/mod.json", manifest("Lost", "gone.frag")),
            ("/out/mod.json", manifest("Out", "../drift/a.frag")),
            ("/big/mod.json", manifest("Big", "a.frag")),
            ("/big/a.frag", "x".repeat(MAX_FILE as usize + 1)),
        ]))
        .await;
        let other = serve(HashMap::from([
            ("/drift/mod.json", manifest("Other", "a.frag")),
            ("/drift/a.frag", "void main() {}".into()),
        ]))
        .await;
        let dir = crate::paths::unique_test_dir("mods-install").join("mods");
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let get = async |base: &str, id: &str| {
            let link = Link::parse(&format!("{base}/{id}/mod.json")).unwrap();
            install(&http, &dir, &link).await
        };
        assert_eq!(get(&good, "drift").await.unwrap(), "Drift");
        std::fs::write(dir.join("drift/a.frag"), "old").unwrap();
        assert_eq!(get(&good, "drift").await.unwrap(), "Drift", "updates");
        for (base, id, why) in [
            (&good, "lost", "404"),
            (&good, "out", "in the mod's folder"),
            (&good, "big", "larger than"),
            (&good, "missing", "404"),
            (&other, "drift", "another mod"),
        ] {
            let error = get(base, id).await.unwrap_err();
            assert!(error.contains(why), "{id}: {error}");
        }
        let mods = super::super::scan(&dir);
        assert_eq!(mods.len(), 1, "nothing half-installed: {mods:?}");
        assert_eq!(
            mods[0].source.as_deref(),
            Some(&*format!("{good}/drift/mod.json"))
        );
        let backdrop = mods[0].found.as_ref().unwrap().backdrop.as_ref().unwrap();
        assert_eq!(backdrop.shader.source, "void main() {}");

        // One put there by hand is not from this link either.
        std::fs::remove_file(dir.join("drift").join(SOURCE_FILE)).unwrap();
        assert!(get(&good, "drift").await.is_err());
    }
}
