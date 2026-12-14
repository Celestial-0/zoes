use crate::composer::save_private;
use crate::fs::fs_for;
use crate::lightbox::size_of;
use gpui_kit::*;
use std::future::Future;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const RETRY: Duration = Duration::from_secs(5);

/// Where a chat's files are: on this machine, or on `host`, whose images are copied into `copies` to draw.
#[derive(Clone)]
pub(crate) struct Files {
    host: Option<String>,
    copies: PathBuf,
}

impl Files {
    pub(crate) fn of(cwd: &str, copies: PathBuf) -> Self {
        Self { host: hosts::split(cwd).0.map(str::to_string), copies }
    }

    pub(crate) fn local(&self) -> bool {
        self.host.is_none()
    }

    /// The chat's folder `cwd` as an absolute path on its machine; a Windows host's is `/C:/…`.
    pub(crate) fn folder<'a>(&self, cwd: &'a str) -> &'a str {
        self.host.as_ref().and_then(|host| cwd.strip_prefix("//")?.strip_prefix(host.as_str())).unwrap_or(cwd)
    }

    /// The desktop's key for `path` as the chat's agent names it.
    pub(crate) fn key(&self, path: &str) -> String {
        match &self.host {
            Some(host) => hosts::place(host, path),
            // A path here written `//devbox/a.png` is `/devbox/a.png`, not the host's `/a.png`.
            // On Windows it is a share, which `\\` names as well.
            None if hosts::split(path).0.is_some() && cfg!(windows) => path.replace('/', "\\"),
            None if hosts::split(path).0.is_some() => format!("/{}", path.trim_start_matches('/')),
            None => path.to_string(),
        }
    }

    /// What draws the image at `key`; a host's draws once it is copied here.
    pub(crate) fn source(&self, key: &str) -> ImageSource {
        if hosts::split(key).0.is_none() {
            return PathBuf::from(key).into();
        }
        let from = (key.to_string(), self.copies.clone());
        ImageSource::from(move |window: &mut Window, cx: &mut App| match window.use_asset::<HostImage>(&from, cx)? {
            Some(copy) => window.use_asset::<ImgResourceLoader>(&Resource::from(copy), cx),
            None => Some(Err(ImageCacheError::Asset("the host's image can't be read".into()))),
        })
    }

    /// The file here that holds the image at `key`, copied from its host unless a copy that reads as an image is. Call it off the UI thread.
    pub(crate) fn open(&self, key: &str) -> Option<PathBuf> {
        if hosts::split(key).0.is_none() {
            return Some(key.into());
        }
        let copy = copy_path(key, &self.copies);
        if size_of(&copy).is_some() { Some(copy) } else { save(key, &self.copies).ok() }
    }
}

/// A host's image as its copy here; `None` when the host has no such image or it is too big to send.
enum HostImage {}

impl Asset for HostImage {
    type Source = (String, PathBuf);
    type Output = Option<PathBuf>;

    fn load((key, copies): Self::Source, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let executor = cx.background_executor().clone();
        async move {
            loop {
                match latest(&key, &copies) {
                    Err(Unreachable) => executor.timer(RETRY).await,
                    Ok(copy) => return copy,
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
struct Unreachable;

/// A fresh copy, or while the host is out of reach the one made earlier. GPUI keeps the answer for good, so with neither
/// it is an error to try again.
fn latest(key: &str, copies: &Path) -> Result<Option<PathBuf>, Unreachable> {
    match save(key, copies) {
        Err(e) if unreachable(e.kind()) => {
            let earlier = copy_path(key, copies);
            if size_of(&earlier).is_some() { Ok(Some(earlier)) } else { Err(Unreachable) }
        }
        saved => Ok(saved.ok()),
    }
}

fn unreachable(kind: ErrorKind) -> bool {
    use ErrorKind::*;
    matches!(kind, NotConnected | TimedOut | ConnectionAborted | ConnectionRefused | ConnectionReset | BrokenPipe)
}

/// Named by a hash of `key`, keeping the extension its format is read from.
fn copy_path(key: &str, copies: &Path) -> PathBuf {
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    let ext = Path::new(key).extension().unwrap_or_default();
    copies.join(format!("{:016x}", hash.finish())).with_extension(ext)
}

fn save(key: &str, copies: &Path) -> io::Result<PathBuf> {
    // A host answers with at most `MAX_READ` bytes, so a bigger image would be saved cut off.
    let bytes = fs_for(key).read(Path::new(key), |len| len <= git::MAX_READ as u64)?.ok_or(ErrorKind::FileTooLarge)?;
    keep(key, &bytes, copies)
}

fn keep(key: &str, bytes: &[u8], copies: &Path) -> io::Result<PathBuf> {
    let copy = copy_path(key, copies);
    // The chat and the preview may copy the same image at once, each into its own part.
    static PARTS: AtomicUsize = AtomicUsize::new(0);
    let part = copy.with_extension(format!("{}.part", PARTS.fetch_add(1, Ordering::Relaxed)));
    save_private(bytes, &part)?;
    std::fs::rename(&part, &copy)?;
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use super::{Files, Unreachable, copy_path, keep, latest};
    use std::path::Path;

    fn png() -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(2, 1).write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn a_hosts_image_is_never_taken_for_the_file_at_the_same_path_here() {
        let (here, there) = (Files::of("/r", "/copies".into()), Files::of("//devbox/r", "/copies".into()));
        assert_eq!((here.key("/tmp/a.png"), here.local()), ("/tmp/a.png".into(), true));
        let share = if cfg!(windows) { r"\\devbox\tmp\a.png" } else { "/devbox/tmp/a.png" };
        assert_eq!(here.key("//devbox/tmp/a.png"), share, "a chat here never reaches a host");
        assert_eq!((there.key("/tmp/a.png"), there.local()), ("//devbox/tmp/a.png".into(), false));
        assert_eq!(Files::of("//pc/C:/r", "/copies".into()).key(r"C:\shots\a.png"), "//pc/C:/shots/a.png");
    }

    #[test]
    fn a_copy_keeps_its_extension_and_two_hosts_same_path_get_two_copies() {
        let dir = Path::new("/copies");
        let copy = copy_path("//devbox/tmp/a.png", dir);
        assert!(copy.starts_with(dir) && copy.extension().unwrap() == "png");
        assert_ne!(copy, copy_path("//studio/tmp/a.png", dir));
    }

    #[test]
    fn a_copy_is_kept_where_only_its_owner_reads_and_a_new_one_replaces_it() {
        let dir = std::env::temp_dir().join(format!("host-image-kept-{}", std::process::id()));
        let key = "//devbox/tmp/a.png";
        let files = Files::of("//devbox/r", dir.clone());
        keep(key, b"cut off", &dir).unwrap();
        assert_eq!(files.open(key), None, "a copy that isn't an image is asked for again");
        let copy = keep(key, &png(), &dir).unwrap();
        assert_eq!(files.open(key), Some(copy));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no part is left behind");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_image_on_a_host_out_of_reach_waits_unless_it_was_copied_earlier() {
        let dir = std::env::temp_dir().join(format!("host-images-{}", std::process::id()));
        let key = "//nowhere/tmp/a.png";
        assert_eq!(latest(key, &dir), Err(Unreachable));
        assert!(!dir.exists());
        keep(key, b"cut off", &dir).unwrap();
        assert_eq!(latest(key, &dir), Err(Unreachable), "a copy that isn't an image is no answer");
        let copy = keep(key, &png(), &dir).unwrap();
        assert_eq!(latest(key, &dir), Ok(Some(copy)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
