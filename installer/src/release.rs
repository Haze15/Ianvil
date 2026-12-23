use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

use rootcause::prelude::*;

/// Published by `.github/workflows/ianvil-build.yml` after each build of `main`.
pub const IPA_URL: &str =
    "https://github.com/Haze15/Ianvil/releases/download/continuous/Ianvil.ipa";

/// Downloads the latest IPA and returns its path. `progress` gets a percentage.
pub async fn download(
    url: &str,
    dir: &Path,
    mut progress: impl FnMut(u64),
) -> Result<PathBuf, Report> {
    let mut response = reqwest::get(url)
        .await
        .context("GitHub est injoignable. Vérifie ta connexion internet.")?
        .error_for_status()
        .context("L'IPA n'est pas disponible sur GitHub pour le moment")?;

    fs::create_dir_all(dir)?;
    // A cut download must not replace the last good file.
    let partial = dir.join("Ianvil.ipa.part");
    let mut file = File::create(&partial).context("Impossible d'écrire le fichier téléchargé")?;
    let total = response.content_length().unwrap_or(0);
    let (mut received, mut shown) = (0, 0);
    while let Some(chunk) = response
        .chunk()
        .await
        .context("Le téléchargement a été coupé")?
    {
        file.write_all(&chunk)
            .context("Impossible d'écrire le fichier téléchargé")?;
        received += chunk.len() as u64;
        let percent = (received * 100).checked_div(total).unwrap_or(0);
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    }
    drop(file);

    let path = dir.join("Ianvil.ipa");
    fs::rename(&partial, &path).context("Impossible d'écrire le fichier téléchargé")?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, net::TcpListener};

    /// Serves one canned HTTP response, then downloads it into `dir`.
    fn fetch(dir: &Path, response: &'static str) -> (Result<PathBuf, Report>, Vec<u64>) {
        #[allow(deprecated)] // Same as in main.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/Ianvil.ipa", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            stream.write_all(response.as_bytes()).unwrap();
        });
        let mut seen = Vec::new();
        let result = tauri::async_runtime::block_on(download(&url, dir, |p| seen.push(p)));
        (result, seen)
    }

    #[test]
    fn keeps_the_last_good_file() {
        let dir = tempfile::tempdir().unwrap();
        let (path, seen) = fetch(
            dir.path(),
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ngood",
        );
        let path = path.unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"good");
        assert_eq!(seen.last(), Some(&100));

        let cut = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nbad";
        assert!(fetch(dir.path(), cut).0.is_err());
        let missing = "HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\n\r\nbad";
        assert!(fetch(dir.path(), missing).0.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"good");
    }
}
