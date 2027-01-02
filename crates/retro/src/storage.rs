//! Files on the SD card, in the game's own directory `GAMES/<ID>/`: read-only assets in
//! `ASSETS/`, and save data in `SAVE/`. See `GAME_FORMAT.md`.

use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;

use board::{BoardFs, BoardSdCard, NoClock};
use embedded_sdmmc::{Directory, File, Mode, SdCardError, ShortFileName, VolumeIdx};
use log::{error, info, warn};

const GAMES_DIR: &str = "GAMES";
const ASSETS_DIR: &str = "ASSETS";
const SAVE_DIR: &str = "SAVE";

type Dir<'a> = Directory<'a, BoardSdCard, NoClock, 4, 4, 1>;
type FsFile<'a> = File<'a, BoardSdCard, NoClock, 4, 4, 1>;
type FsError = embedded_sdmmc::Error<SdCardError>;

/// Why an [`Assets`] or [`Saves`] call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageError {
    /// There's no SD card, or it couldn't be read. The next call tries the card again, so it
    /// may work once one is inserted.
    NoCard,
    /// The file doesn't exist, or neither does a directory on its path, the game's own
    /// directory included.
    NotFound,
    /// Not a FAT 8.3 name (up to 8 characters, optionally a `.` and up to 3 more), or, for
    /// saves, a path with a `/`. Also returned for every call when the package name isn't a
    /// valid game id.
    InvalidName,
    /// The file is longer than the buffer it's read into.
    TooLarge,
    /// The card is full.
    Full,
    /// Anything else the card or its file system got wrong. The details are logged.
    Io,
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoCard => "no SD card",
            Self::NotFound => "file not found",
            Self::InvalidName => "invalid file name",
            Self::TooLarge => "file larger than the buffer",
            Self::Full => "SD card full",
            Self::Io => "SD card error",
        })
    }
}

impl core::error::Error for StorageError {}

impl From<FsError> for StorageError {
    fn from(e: FsError) -> Self {
        match e {
            FsError::NotFound => Self::NotFound,
            FsError::FilenameError(_) | FsError::OpenedDirAsFile | FsError::OpenedFileAsDir => {
                Self::InvalidName
            }
            FsError::NotEnoughSpace => Self::Full,
            FsError::DeviceError(e) => {
                warn!("SD card: {e:?}");
                Self::NoCard
            }
            e => {
                warn!("SD card: {e:?}");
                Self::Io
            }
        }
    }
}

/// Which directory of the game's a path is in.
#[derive(Clone, Copy)]
enum Area {
    Assets,
    Saves,
}

/// The SD card, mounted the first time a game uses it.
pub(crate) struct Storage {
    fs: BoardFs,
    /// `None` if the package name isn't a valid game id.
    id: Option<ShortFileName>,
    mounted: Cell<bool>,
}

impl Storage {
    /// `package` is the game's package name, whose upper-cased form is its directory on the card.
    pub(crate) fn new(sd_card: BoardSdCard, package: &str) -> Self {
        let id = ShortFileName::create_from_str(package)
            .ok()
            .filter(|id| id.extension().is_empty());
        if id.is_none() {
            error!("package name `{package}` isn't a valid game id, the SD card is unusable");
        }
        Self {
            fs: BoardFs::new(sd_card, NoClock),
            id,
            mounted: Cell::new(false),
        }
    }

    fn mount(&self) -> Result<(), StorageError> {
        if !self.mounted.get() {
            if let Err(e) = self.fs.device(|card| board::mount_sd_card(card)) {
                warn!("SD card: {e:?}");
                return Err(StorageError::NoCard);
            }
            self.mounted.set(true);
        }
        Ok(())
    }

    /// Runs `f` on the directory `path` is in, and the file name at its end. With `create`, the
    /// area's directory is made if it's missing.
    fn with_dir<R>(
        &self,
        area: Area,
        path: &str,
        create: bool,
        f: impl FnOnce(&Dir, ShortFileName) -> Result<R, StorageError>,
    ) -> Result<R, StorageError> {
        let id = self.id.as_ref().ok_or(StorageError::InvalidName)?;
        let (dirs, file) = match area {
            Area::Assets => path.rsplit_once('/').unwrap_or(("", path)),
            Area::Saves => ("", path),
        };
        let file = short_name(file)?;
        self.mount()?;

        let result = (|| {
            let volume = self.fs.open_volume(VolumeIdx(0))?;
            // One directory open at a time: embedded-sdmmc only allows a few.
            let mut dir = volume.open_root_dir()?;
            dir.change_dir(GAMES_DIR)?;
            dir.change_dir(*id)?;
            match area {
                Area::Assets => {
                    dir.change_dir(ASSETS_DIR)?;
                    for name in dirs.split('/').filter(|_| !dirs.is_empty()) {
                        dir.change_dir(short_name(name)?)?;
                    }
                }
                Area::Saves => {
                    if create && !dir.directory_entry_exists(SAVE_DIR) {
                        info!("creating {SAVE_DIR}/");
                        dir.make_dir_in_dir(SAVE_DIR)?;
                    }
                    dir.change_dir(SAVE_DIR)?;
                }
            }
            let result = f(&dir, file)?;
            dir.close()?;
            volume.close()?;
            Ok(result)
        })();
        if matches!(result, Err(StorageError::NoCard | StorageError::Io)) {
            // The card may have been pulled out or swapped: initialize it again next time.
            self.mounted.set(false);
        }
        result
    }

    fn len(&self, area: Area, path: &str) -> Result<u32, StorageError> {
        self.with_dir(area, path, false, |dir, name| {
            let entry = dir.find_directory_entry(name)?;
            if entry.attributes.is_directory() {
                return Err(StorageError::InvalidName);
            }
            Ok(entry.size)
        })
    }

    fn read(&self, area: Area, path: &str) -> Result<Vec<u8>, StorageError> {
        self.with_file(area, path, |file| {
            let mut data = alloc::vec![0; file.length() as usize];
            let len = read_full(file, &mut data)?;
            data.truncate(len);
            Ok(data)
        })
    }

    fn read_into(&self, area: Area, path: &str, buf: &mut [u8]) -> Result<usize, StorageError> {
        self.with_file(area, path, |file| {
            if file.length() as usize > buf.len() {
                return Err(StorageError::TooLarge);
            }
            read_full(file, buf)
        })
    }

    fn read_at(
        &self,
        area: Area,
        path: &str,
        offset: u32,
        buf: &mut [u8],
    ) -> Result<usize, StorageError> {
        self.with_file(area, path, |file| {
            if offset >= file.length() {
                return Ok(0);
            }
            file.seek_from_start(offset)?;
            read_full(file, buf)
        })
    }

    fn with_file<R>(
        &self,
        area: Area,
        path: &str,
        f: impl FnOnce(&FsFile) -> Result<R, StorageError>,
    ) -> Result<R, StorageError> {
        self.with_dir(area, path, false, |dir, name| {
            let file = dir.open_file_in_dir(name, Mode::ReadOnly)?;
            let result = f(&file)?;
            file.close()?;
            Ok(result)
        })
    }

    fn write(&self, name: &str, data: &[u8]) -> Result<(), StorageError> {
        self.with_dir(Area::Saves, name, true, |dir, name| {
            let file = dir.open_file_in_dir(name, Mode::ReadWriteCreateOrTruncate)?;
            file.write(data)?;
            // Writes the file's new length to its directory entry.
            file.close()?;
            Ok(())
        })
    }

    fn remove(&self, name: &str) -> Result<(), StorageError> {
        let result = self.with_dir(Area::Saves, name, false, |dir, name| {
            if dir.find_directory_entry(name)?.attributes.is_directory() {
                return Err(StorageError::InvalidName);
            }
            dir.delete_entry_in_dir(name)?;
            Ok(())
        });
        match result {
            Err(StorageError::NotFound) => Ok(()),
            result => result,
        }
    }
}

/// Parses one component of a path, rejecting the names embedded-sdmmc gives a special meaning.
fn short_name(name: &str) -> Result<ShortFileName, StorageError> {
    if matches!(name, "" | "." | "..") {
        return Err(StorageError::InvalidName);
    }
    ShortFileName::create_from_str(name).map_err(|_| StorageError::InvalidName)
}

/// Reads until `buf` is full or the file ends, returning the number of bytes read.
fn read_full(file: &FsFile, buf: &mut [u8]) -> Result<usize, StorageError> {
    let mut len = 0;
    while len < buf.len() && !file.is_eof() {
        len += file.read(&mut buf[len..])?;
    }
    Ok(len)
}

/// The game's read-only files, in `GAMES/<ID>/ASSETS/` on the SD card. Get it with
/// [`crate::Context::assets`].
///
/// Paths are relative to `ASSETS/` and may go through directories: `"LEVELS/LEVEL1.BIN"`.
/// Every part must be a FAT 8.3 name; case doesn't matter.
///
/// Each call reads the card, which takes milliseconds and more for large files: load what's
/// needed in [`crate::Game::init`] or between levels, not every frame.
#[derive(Clone, Copy)]
pub struct Assets<'a>(pub(crate) &'a Storage);

impl Assets<'_> {
    /// The whole file, in a new `Vec`.
    pub fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        self.0.read(Area::Assets, path)
    }

    /// Reads the whole file into the start of `buf`, returning its length. Fails with
    /// [`StorageError::TooLarge`], reading nothing, if it doesn't fit.
    pub fn read_into(&self, path: &str, buf: &mut [u8]) -> Result<usize, StorageError> {
        self.0.read_into(Area::Assets, path, buf)
    }

    /// Reads from `offset` in the file until `buf` is full or the file ends, returning the
    /// number of bytes read: `0` past the end. For files too large to load at once.
    pub fn read_at(&self, path: &str, offset: u32, buf: &mut [u8]) -> Result<usize, StorageError> {
        self.0.read_at(Area::Assets, path, offset, buf)
    }

    /// The file's length in bytes.
    pub fn len(&self, path: &str) -> Result<u32, StorageError> {
        self.0.len(Area::Assets, path)
    }
}

/// The game's save files, in `GAMES/<ID>/SAVE/` on the SD card, kept between boots and game
/// updates. Get it with [`crate::Context::saves`].
///
/// Names are FAT 8.3 names, such as `"SCORES.DAT"`; case doesn't matter, and there are no
/// subdirectories. `SAVE/` is made by the first [`Saves::write`].
///
/// A file is written in place, so the console losing power in the middle of a write can leave
/// it cut short or mixed up. Games that can't afford to lose a save should check what they read
/// back (a length, a version, a checksum). Writing takes milliseconds: do it when something
/// changed, such as at game over, not every frame.
#[derive(Clone, Copy)]
pub struct Saves<'a>(pub(crate) &'a Storage);

impl Saves<'_> {
    /// The whole file, in a new `Vec`.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, StorageError> {
        self.0.read(Area::Saves, name)
    }

    /// Reads the whole file into the start of `buf`, returning its length. Fails with
    /// [`StorageError::TooLarge`], reading nothing, if it doesn't fit.
    pub fn read_into(&self, name: &str, buf: &mut [u8]) -> Result<usize, StorageError> {
        self.0.read_into(Area::Saves, name, buf)
    }

    /// The file's length in bytes.
    pub fn len(&self, name: &str) -> Result<u32, StorageError> {
        self.0.len(Area::Saves, name)
    }

    /// Replaces the file's contents with `data`, creating it if needed.
    pub fn write(&self, name: &str, data: &[u8]) -> Result<(), StorageError> {
        self.0.write(name, data)
    }

    /// Deletes the file. Succeeds if there was none.
    pub fn remove(&self, name: &str) -> Result<(), StorageError> {
        self.0.remove(name)
    }
}
