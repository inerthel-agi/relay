//! Read-only details for the panel's allowed-game list: the version-resource name and
//! publisher, the shell icon, and anti-cheat components recognised by file name. Nothing
//! here starts, opens for execution, or inspects a running game.
use base64::Engine as _;
use serde::Serialize;
use std::path::Path;

pub(crate) const MAX_GAMES: usize = 64;
/// Directory entries read per folder; game folders are small, a library root is not scanned.
const MAX_ENTRIES: usize = 4096;
/// The executable's folder and up to three parents (Unreal keeps it in Binaries\Win64).
const MAX_FOLDERS: usize = 4;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    pub executable: String,
    pub name: String,
    pub publisher: String,
    /// `data:image/x-icon` URL, empty when Windows has no icon for the file.
    pub icon: String,
    pub anti_cheats: Vec<&'static str>,
    /// False when the file is no longer there (unplugged drive, uninstalled game).
    pub available: bool,
}

fn file_stem(executable: &str) -> String {
    Path::new(executable)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(executable)
        .to_owned()
}

pub(crate) fn describe(executable: &str) -> GameInfo {
    let mut info = GameInfo {
        executable: executable.to_owned(),
        name: file_stem(executable),
        publisher: String::new(),
        icon: String::new(),
        anti_cheats: Vec::new(),
        available: false,
    };
    // The same validation as adding a game: a path the panel sends cannot point Relay at a
    // system or browser image.
    let Some(path) = super::platform::canonical_game(Path::new(executable)) else {
        return info;
    };
    info.available = true;
    info.anti_cheats = anti_cheats(&path, |dir| {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .take(MAX_ENTRIES)
                    .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default()
    });
    #[cfg(windows)]
    {
        let (name, publisher) = super::platform::game_labels(&path);
        if let Some(name) = name {
            info.name = name;
        }
        info.publisher = publisher.unwrap_or_default();
        if let Some((width, height, bgra)) = super::platform::game_icon(&path) {
            info.icon = format!(
                "data:image/x-icon;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(ico(width, height, &bgra))
            );
        }
    }
    info
}

/// Known anti-cheat components, matched on lower-case file or folder names.
fn signature(name: &str) -> Option<&'static str> {
    let ext = |suffix: &str| name.ends_with(suffix);
    Some(match name {
        "battleye" => "BattlEye",
        n if n.starts_with("beservice") || ext("_be.exe") => "BattlEye",
        n if n.starts_with("easyanticheat") || n == "start_protected_game.exe" => "Easy Anti-Cheat",
        n if n.starts_with("eaanticheat") => "EA Javelin",
        "randgrid.sys" => "Ricochet",
        "gameguard" | "gameguard.des" => "nProtect GameGuard",
        "xigncode" => "XIGNCODE3",
        "anticheatexpert" => "Anti-Cheat Expert",
        "hoyokprotect.sys" => "HoYoKProtect",
        n if n.starts_with("mhyprot") && ext(".sys") => "mhyprot",
        "equ8" => "EQU8",
        _ => return None,
    })
}

fn anti_cheats(exe: &Path, mut list: impl FnMut(&Path) -> Vec<String>) -> Vec<&'static str> {
    let mut found = Vec::new();
    let mut add = |label| {
        if !found.contains(&label) {
            found.push(label);
        }
    };
    if exe
        .ancestors()
        .filter_map(|dir| dir.file_name()?.to_str())
        .any(|name| name.eq_ignore_ascii_case("Riot Games"))
    {
        add("Riot Vanguard");
    }
    for dir in exe.ancestors().skip(1).take(MAX_FOLDERS) {
        // Stop below a top-level folder (`D:\Games`) or a store library: siblings there are
        // other games.
        let library = dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.eq_ignore_ascii_case("common") || n.eq_ignore_ascii_case("steamapps")
        });
        if library || dir.parent().and_then(Path::parent).is_none() {
            break;
        }
        for name in list(dir) {
            if let Some(label) = signature(&name.to_ascii_lowercase()) {
                add(label);
            }
        }
    }
    found
}

/// One-image .ico (32-bit BGRA, bottom-up, empty AND mask): WebView2 shows it with alpha.
fn ico(width: u32, height: u32, bgra_top_down: &[u8]) -> Vec<u8> {
    let row = width as usize * 4;
    let mask = (width as usize).div_ceil(32) * 4 * height as usize;
    let image = 40 + bgra_top_down.len() + mask;
    let side = |v: u32| if v >= 256 { 0 } else { v as u8 };
    let mut out = Vec::with_capacity(22 + image);
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0, side(width), side(height), 0, 0]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&(image as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32 * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for line in bgra_top_down.chunks_exact(row).rev() {
        out.extend_from_slice(line);
    }
    out.resize(22 + image, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scan(exe: &str, folders: &[(&str, &[&str])]) -> Vec<&'static str> {
        let mut seen = Vec::new();
        let found = anti_cheats(Path::new(exe), |dir| {
            seen.push(dir.to_path_buf());
            folders
                .iter()
                .find(|(path, _)| Path::new(path) == dir)
                .map(|(_, names)| names.iter().map(|n| n.to_string()).collect())
                .unwrap_or_default()
        });
        assert!(
            seen.iter()
                .all(|dir| dir.parent().and_then(Path::parent).is_some()),
            "never lists a drive or a top-level library folder: {seen:?}"
        );
        found
    }

    #[test]
    fn anti_cheats_are_found_in_the_game_folder_and_its_parents() {
        assert_eq!(
            scan(
                r"F:\Rockstar Games\Grand Theft Auto V Legacy\GTA5.exe",
                &[(
                    r"F:\Rockstar Games\Grand Theft Auto V Legacy",
                    &["BattlEye", "GTA5.exe", "GTA5_BE.exe", "PlayGTAV.exe"]
                )]
            ),
            ["BattlEye"]
        );
        assert_eq!(
            scan(
                r"D:\SteamLibrary\steamapps\common\Moon\Moon\Binaries\Win64\Moon-Win64-Shipping.exe",
                &[
                    (
                        r"D:\SteamLibrary\steamapps\common\Moon",
                        &["EasyAntiCheat", "start_protected_game.exe"]
                    ),
                    (r"D:\SteamLibrary\steamapps\common", &["BattlEye"]),
                ]
            ),
            ["Easy Anti-Cheat"],
            "a sibling game in the library is not this game's anti-cheat"
        );
        assert_eq!(
            scan(r"C:\Riot Games\VALORANT\live\VALORANT.exe", &[]),
            ["Riot Vanguard"]
        );
        assert_eq!(
            scan(
                r"C:\Games\Quiet\Quiet.exe",
                &[
                    (r"C:\Games\Quiet", &["Quiet.exe", "readme.txt", "be.exe"]),
                    (r"C:\Games", &["BattlEye"])
                ]
            ),
            Vec::<&str>::new()
        );
        assert_eq!(
            scan(r"C:\Quiet.exe", &[(r"C:\", &["BattlEye"])]),
            Vec::<&str>::new()
        );
        for (name, label) in [
            ("EAAntiCheat.GameServiceLauncher.exe", "EA Javelin"),
            ("randgrid.sys", "Ricochet"),
            ("GameGuard", "nProtect GameGuard"),
            ("EasyAntiCheat_EOS", "Easy Anti-Cheat"),
            ("BEService_x64.exe", "BattlEye"),
        ] {
            assert_eq!(signature(&name.to_ascii_lowercase()), Some(label), "{name}");
        }
    }

    #[test]
    fn an_unavailable_game_keeps_its_file_name_and_no_details() {
        let missing = PathBuf::from(r"Z:\Unplugged\Game\Moon.exe");
        let info = describe(missing.to_str().unwrap());
        assert_eq!((info.name.as_str(), info.available), ("Moon", false));
        assert!(info.icon.is_empty() && info.anti_cheats.is_empty() && info.publisher.is_empty());
    }

    #[test]
    fn icon_file_is_a_single_bottom_up_32_bit_image() {
        // 2x2: top row red, bottom row blue (BGRA).
        let pixels = [
            0, 0, 255, 255, 0, 0, 255, 255, 255, 0, 0, 255, 255, 0, 0, 255,
        ];
        let file = ico(2, 2, &pixels);
        assert_eq!(&file[..6], &[0, 0, 1, 0, 1, 0]);
        assert_eq!((file[6], file[7]), (2, 2));
        assert_eq!(
            u32::from_le_bytes(file[14..18].try_into().unwrap()) as usize,
            file.len() - 22
        );
        assert_eq!(
            i32::from_le_bytes(file[30..34].try_into().unwrap()),
            4,
            "XOR + AND height"
        );
        assert_eq!(
            &file[62..66],
            &[255, 0, 0, 255],
            "the bottom row comes first"
        );
        assert_eq!(file.len(), 22 + 40 + 16 + 8);
    }
}
