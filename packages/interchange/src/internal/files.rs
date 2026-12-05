//! Bundle-relative names and filesystem access.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::{InterchangeError, too_large, unsafe_path};

pub(super) fn component(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

pub(super) fn check_path(path: &str) -> Result<(), InterchangeError> {
    if path.split('/').all(component) {
        Ok(())
    } else {
        Err(unsafe_path(Path::new(path)))
    }
}

pub(super) struct Directory {
    path: PathBuf,
    root: platform::DirectoryHandle,
}

impl Directory {
    pub(super) fn open(path: &Path, create: bool) -> Result<Self, InterchangeError> {
        if create {
            fs::create_dir_all(path).map_err(|source| io_error(path, source))?;
        }
        // Components normalize a trailing slash or dot so it cannot bypass checking the root.
        let normalized: PathBuf = path.components().collect();
        let normalized = if normalized.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &normalized
        };
        let root =
            platform::open_root(normalized).map_err(|source| open_error(normalized, source))?;
        Ok(Self {
            path: normalized.to_owned(),
            root,
        })
    }

    pub(super) fn check_output_paths<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), InterchangeError> {
        for relative in paths {
            let path = self.path.join(relative);
            match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_symlink() => return Err(unsafe_path(&path)),
                Ok(_) => return Err(io_error(&path, io::ErrorKind::AlreadyExists.into())),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(io_error(&path, error)),
            }
        }
        Ok(())
    }

    pub(super) fn read(
        &self,
        relative: &str,
        available: &mut usize,
    ) -> Result<Vec<u8>, InterchangeError> {
        let (parent, path, name) = self.parent(relative, false)?;
        let file = platform::open_file(&parent, name, false)
            .map_err(|source| open_error(&path, source))?;
        if !file
            .metadata()
            .map_err(|source| io_error(&path, source))?
            .is_file()
        {
            return Err(unsafe_path(&path));
        }

        let mut bytes = Vec::new();
        file.take(*available as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|source| io_error(&path, source))?;
        *available = available.checked_sub(bytes.len()).ok_or_else(too_large)?;
        Ok(bytes)
    }

    pub(super) fn write(&self, relative: &str, contents: &[u8]) -> Result<(), InterchangeError> {
        let (parent, path, name) = self.parent(relative, true)?;
        let mut file =
            platform::open_file(&parent, name, true).map_err(|source| open_error(&path, source))?;
        file.write_all(contents)
            .map_err(|source| io_error(&path, source))
    }

    fn parent<'a>(
        &self,
        relative: &'a str,
        create: bool,
    ) -> Result<(platform::DirectoryHandle, PathBuf, &'a str), InterchangeError> {
        check_path(relative)?;
        let mut names = relative.rsplitn(2, '/');
        let name = names.next().expect("checked path");
        let mut path = self.path.clone();
        let mut parent =
            platform::clone_directory(&self.root).map_err(|source| io_error(&path, source))?;
        if let Some(directories) = names.next() {
            for directory in directories.split('/') {
                path.push(directory);
                parent = platform::open_directory(&parent, directory, create)
                    .map_err(|source| open_error(&path, source))?;
            }
        }
        path.push(name);
        Ok((parent, path, name))
    }
}

fn io_error(path: &Path, source: io::Error) -> InterchangeError {
    InterchangeError::Io {
        path: path.to_owned(),
        source,
    }
}

fn open_error(path: &Path, source: io::Error) -> InterchangeError {
    if platform::is_unsafe(&source)
        || fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink())
    {
        unsafe_path(path)
    } else {
        io_error(path, source)
    }
}

#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "arm",
            target_arch = "aarch64",
            target_arch = "riscv64",
        )
    )
))]
mod platform {
    use std::ffi::{CString, c_char, c_int};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::fs::OpenOptionsExt;

    use super::*;

    // Flags for Darwin and the Linux ABIs selected above.
    #[cfg(target_os = "macos")]
    const NOFOLLOW: c_int = 0x100;
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    const NOFOLLOW: c_int = 0x8000;
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm"))
    ))]
    const NOFOLLOW: c_int = 0x20000;

    #[cfg(target_os = "macos")]
    const READ: c_int = NOFOLLOW | 0x01000000 | 0x4; // O_CLOEXEC | O_NONBLOCK
    #[cfg(target_os = "linux")]
    const READ: c_int = NOFOLLOW | 0x80000 | 0x800;

    #[cfg(target_os = "macos")]
    const CREATE: c_int = READ | 1 | 0x200 | 0x800; // O_WRONLY | O_CREAT | O_EXCL
    #[cfg(target_os = "linux")]
    const CREATE: c_int = READ | 1 | 0x40 | 0x80;

    #[cfg(target_os = "macos")]
    type Mode = u16;
    #[cfg(target_os = "linux")]
    type Mode = u32;

    unsafe extern "C" {
        fn openat(fd: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
        fn mkdirat(fd: c_int, path: *const c_char, mode: Mode) -> c_int;
    }

    pub(super) type DirectoryHandle = File;

    pub(super) fn open_root(path: &Path) -> io::Result<File> {
        directory(
            fs::OpenOptions::new()
                .read(true)
                .custom_flags(READ)
                .open(path)?,
        )
    }

    pub(super) fn clone_directory(parent: &File) -> io::Result<File> {
        parent.try_clone()
    }

    pub(super) fn open_directory(parent: &File, name: &str, create: bool) -> io::Result<File> {
        let name = c_name(name)?;
        if create {
            // SAFETY: The directory FD is live and the name is a single terminated component.
            if unsafe { mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o777) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error);
                }
            }
        }
        directory(open_at(parent, &name, READ)?)
    }

    pub(super) fn open_file(parent: &File, name: &str, create: bool) -> io::Result<File> {
        open_at(parent, &c_name(name)?, if create { CREATE } else { READ })
    }

    pub(super) fn is_unsafe(error: &io::Error) -> bool {
        #[cfg(target_os = "macos")]
        const ELOOP: i32 = 62;
        #[cfg(target_os = "linux")]
        const ELOOP: i32 = 40;
        error.raw_os_error() == Some(ELOOP) || error.kind() == io::ErrorKind::NotADirectory
    }

    fn c_name(name: &str) -> io::Result<CString> {
        CString::new(name).map_err(io::Error::other)
    }

    fn directory(file: File) -> io::Result<File> {
        if file.metadata()?.is_dir() {
            Ok(file)
        } else {
            Err(io::Error::from(io::ErrorKind::NotADirectory))
        }
    }

    fn open_at(parent: &File, name: &CString, flags: c_int) -> io::Result<File> {
        // SAFETY: The directory FD stays live. The component is terminated and mode is promoted
        // to C int for the variadic function. A successful call returns an owned descriptor.
        let fd = unsafe { openat(parent.as_raw_fd(), name.as_ptr(), flags, 0o666 as c_int) };
        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(unsafe { File::from_raw_fd(fd) })
        }
    }
}

#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "arm",
            target_arch = "aarch64",
            target_arch = "riscv64",
        )
    )
)))]
mod platform {
    use super::*;

    pub(super) type DirectoryHandle = PathBuf;

    pub(super) fn open_root(path: &Path) -> io::Result<PathBuf> {
        if fs::symlink_metadata(path)?.is_dir() {
            Ok(path.to_owned())
        } else {
            Err(io::Error::from(io::ErrorKind::NotADirectory))
        }
    }

    pub(super) fn clone_directory(parent: &Path) -> io::Result<PathBuf> {
        Ok(parent.to_owned())
    }

    pub(super) fn open_directory(parent: &Path, name: &str, create: bool) -> io::Result<PathBuf> {
        let path = parent.join(name);
        if create {
            fs::create_dir(&path).or_else(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    Ok(())
                } else {
                    Err(error)
                }
            })?;
        }
        open_root(&path)
    }

    pub(super) fn open_file(parent: &Path, name: &str, create: bool) -> io::Result<File> {
        let path = parent.join(name);
        if create {
            File::create_new(path)
        } else if fs::symlink_metadata(&path)?.is_file() {
            File::open(path)
        } else {
            Err(io::Error::from(io::ErrorKind::NotADirectory))
        }
    }

    pub(super) fn is_unsafe(error: &io::Error) -> bool {
        error.kind() == io::ErrorKind::NotADirectory
    }
}
