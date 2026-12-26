#![allow(clippy::unwrap_used)]

use super::compare::{Signature, remove_frame};
use super::composer::{Plate, compose};
use super::extractor::names_server;
use super::picture::{Area, Picture};
use super::request::IconRequest;
use super::*;
use crate::system::{LinkTarget, LinkWriter};
use crate::testing::{TestFolder, on_shell_thread};
use nara_core::model::{AppEntry, Category, EntryKind, LaunchKind, LaunchSpec, Moment, Sources};
use nara_core::storage::Paths;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

// ---- Pictures and icon files made from scratch, so that nothing has to be installed --------------

fn paint(width: usize, height: usize, colour: impl Fn(usize, usize) -> [u8; 4]) -> Picture {
    let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    let rgba = places.map(|(x, y)| colour(x, y));
    Picture {
        width,
        height,
        pixels: rgba.map(|[r, g, b, a]| [b, g, r, a]).collect(),
    }
}

fn distance(x: usize, y: usize, middle: f64) -> f64 {
    (x as f64 + 0.5 - middle).hypot(y as f64 + 0.5 - middle)
}

fn circle(canvas: usize, radius: f64, [r, g, b]: [u8; 3]) -> Picture {
    paint(canvas, canvas, |x, y| {
        let inside = radius - distance(x, y, canvas as f64 / 2.0) + 0.5;
        // Black where nothing is drawn, as in most files: exactly what makes dark edges when it is done wrong.
        match (inside.clamp(0.0, 1.0) * 255.0) as u8 {
            0 => [0; 4],
            alpha => [r, g, b, alpha],
        }
    })
}

/// The picture as an uncompressed bitmap of an icon. Without `alpha`, only the mask says what is empty.
fn bitmap(picture: &Picture, bits: usize, alpha: bool) -> Vec<u8> {
    let (width, height) = (picture.width, picture.height);
    let stride = (width * bits).div_ceil(32) * 4;
    let mask_stride = width.div_ceil(32) * 4;
    let mut colours = vec![0u8; stride * height];
    let mut mask = vec![0u8; mask_stride * height];
    let mut palette: Vec<[u8; 3]> = Vec::new();
    for (index, &[b, g, r, a]) in picture.pixels.iter().enumerate() {
        let (x, row) = (index % width, height - 1 - index / width);
        if a == 0 {
            mask[row * mask_stride + x / 8] |= 0x80 >> (x % 8);
        }
        let row = &mut colours[row * stride..][..stride];
        if bits <= 8 {
            let colour = [b, g, r];
            let known = palette.iter().position(|&known| known == colour);
            let index = known.unwrap_or_else(|| {
                palette.push(colour);
                palette.len() - 1
            });
            row[x * bits / 8] |= (index << (8 - bits - x * bits % 8)) as u8;
        } else {
            row[x * bits / 8..][..3].copy_from_slice(&[b, g, r]);
            if bits == 32 && alpha {
                row[x * 4 + 3] = a;
            }
        }
    }
    let mut data = Vec::new();
    let mut long = |value: usize| data.extend((value as u32).to_le_bytes());
    [
        40,
        width,
        height * 2,
        1 | bits << 16,
        0,
        colours.len() + mask.len(),
        0,
        0,
        0,
        0,
    ]
    .into_iter()
    .for_each(&mut long);
    if bits <= 8 {
        palette.resize(1 << bits, [0; 3]);
        data.extend(palette.iter().flat_map(|&[b, g, r]| [b, g, r, 0]));
    }
    [data, colours, mask].concat()
}

/// Side, bits and data of each.
fn container(frames: &[(usize, usize, &[u8])]) -> Vec<u8> {
    let mut file = vec![0, 0, 1, 0, frames.len() as u8, 0];
    let mut start = 6 + frames.len() * 16;
    for (side, bits, data) in frames {
        file.extend([*side as u8, *side as u8, 0, 0, 1, 0, *bits as u8, 0]);
        file.extend((data.len() as u32).to_le_bytes());
        file.extend((start as u32).to_le_bytes());
        start += data.len();
    }
    frames.iter().for_each(|(_, _, data)| file.extend(*data));
    file
}

fn icon_file_of(picture: &Picture, bits: usize, alpha: bool) -> Vec<u8> {
    container(&[(picture.width, bits, &bitmap(picture, bits, alpha))])
}

/// The colour of an empty pixel means nothing.
fn assert_same(expected: &Picture, actual: &Picture) {
    assert_eq!(
        (expected.width, expected.height),
        (actual.width, actual.height)
    );
    let pixels = expected.pixels.iter().zip(&actual.pixels).enumerate();
    for (index, (expected, actual)) in pixels {
        let are_empty = expected[3] == 0 && actual[3] == 0;
        assert!(
            are_empty || expected == actual,
            "{index}: {expected:?} {actual:?}"
        );
    }
}

// ---- Reading ------------------------------------------------------------------------------------

#[test]
fn png_files_read_back_exactly() {
    let noise = |x: usize, y: usize| ((x * 2654435761) ^ (y * 40503)) as u8;
    let picture = paint(33, 17, |x, y| {
        [
            (x * 7) as u8,
            noise(x, y),
            (y * 9) as u8,
            if x < 5 { 0 } else { noise(y, x) | 1 },
        ]
    });
    let decoded = decoder::decode(&picture.to_png().unwrap()).unwrap();
    assert_same(&picture, &decoded);
}

#[test]
fn reads_icon_frames_of_every_depth() {
    // Another picture after any flip.
    let picture = paint(20, 20, |x, y| match (x, y) {
        (..4, _) => [0; 4],
        (_, ..6) => [200, 30, 40, 255],
        (15.., _) => [10, 220, 60, 255],
        _ => [20, 40, 230, 255],
    });
    for (bits, alpha) in [(4, false), (8, false), (24, false), (32, true), (32, false)] {
        let icon = frames::from_ico(&icon_file_of(&picture, bits, alpha));
        assert_same(&picture, &icon.unwrap());
    }
    let mono = paint(16, 16, |x, y| match (x, y) {
        (..3, _) => [0; 4],
        (_, ..5) => [255; 4],
        _ => [0, 0, 0, 255],
    });
    assert_same(
        &mono,
        &frames::from_ico(&icon_file_of(&mono, 1, false)).unwrap(),
    );
}

#[test]
fn takes_the_largest_frame_but_not_a_poorly_coloured_one() {
    let small = bitmap(&circle(16, 8.0, [200, 0, 0]), 32, true);
    let medium = bitmap(&circle(48, 24.0, [0, 200, 0]), 32, true);
    let large = bitmap(&paint(64, 64, |_, _| [0, 0, 255, 255]), 4, false);
    let width = |frames: &[_]| frames::from_ico(&container(frames)).unwrap().width;
    assert_eq!(width(&[(16, 32, &small), (48, 32, &medium)]), 48);
    assert_eq!(width(&[(64, 4, &large), (48, 32, &medium)]), 48);
}

#[test]
fn reads_png_frames_and_survives_damaged_ones() {
    let png = circle(256, 120.0, [90, 60, 200]).to_png().unwrap();
    let spare = bitmap(&circle(32, 16.0, [1, 2, 3]), 32, true);
    let width = |frames: &[_]| frames::from_ico(&container(frames)).unwrap().width;
    assert_eq!(width(&[(0, 32, &png)]), 256);
    assert_eq!(width(&[(0, 32, &png[..60]), (32, 32, &spare)]), 32);
    assert!(frames::from_ico(&[0, 0, 1, 0, 9, 0, 1, 2, 3]).is_none());
    assert!(frames::from_ico(b"not an icon").is_none());
}

#[test]
fn damaged_icons_do_no_harm() {
    let picture = circle(24, 12.0, [200, 100, 0]);
    for bits in [1, 4, 8, 24, 32] {
        let whole = bitmap(&picture, bits, true);
        for length in 0..whole.len() {
            let _ = frames::decode_bitmap(&whole[..length]);
        }
        // Every byte of the header, as large and as small as it can be.
        for (at, value) in (0..40).flat_map(|at| [0, 1, 0x7F, 0x80, 0xFF].map(|value| (at, value)))
        {
            let mut broken = whole.clone();
            broken[at] = value;
            let _ = frames::decode_bitmap(&broken);
        }
    }
}

#[test]
fn shell_bitmaps_come_out_upright_with_plain_colours() {
    let half = paint(20, 20, |x, y| match (x, y) {
        (_, ..5) => [200, 100, 50, 255],
        (..10, _) => [0; 4],
        _ => [100, 50, 25, 128],
    });
    for is_bottom_up in [true, false] {
        let picture = gdi::from_shell(&gdi::bitmap(&half, is_bottom_up)).unwrap();
        assert_eq!(picture.pixels[0], [50, 100, 200, 255]);
        // Half of the same colour.
        assert_eq!(picture.pixels[399], [50, 100, 199, 128]);
    }
}

#[test]
fn shell_bitmaps_without_alpha_are_opaque_and_plain_ones_are_left_alone() {
    let first = |colour: [u8; 4]| {
        let bitmap = gdi::bitmap(&paint(8, 8, |_, _| colour), true);
        gdi::from_shell(&bitmap).map(|picture| picture.pixels[0])
    };
    assert_eq!(first([10, 20, 30, 0]), Some([30, 20, 10, 255]));
    assert_eq!(first([250, 20, 30, 100]), Some([30, 20, 250, 100]));
    assert_eq!(first([0; 4]), None);
}

// ---- Drawing ------------------------------------------------------------------------------------

#[test]
fn light_shapes_get_no_dark_edge() {
    let icon = compose(&circle(256, 100.0, [250, 240, 90]), 128).unwrap();
    for [_, g, r, a] in icon.pixels {
        assert!(a == 0 || r >= 248 && g >= 237, "{r} {g} {a}");
    }
}

#[test]
fn margins_go_and_every_shape_ends_up_about_equally_large() {
    let round = paint(256, 256, |x, y| {
        let is_inside = x.abs_diff(60).pow(2) + y.abs_diff(180).pow(2) < 50 * 50;
        if is_inside { [200, 0, 90, 255] } else { [0; 4] }
    });
    let tile = paint(48, 48, |_, _| [0, 90, 200, 255]);
    let banner = paint(200, 200, |_, y| {
        if (80..130).contains(&y) {
            [0, 90, 200, 255]
        } else {
            [0; 4]
        }
    });
    let areas = [round, tile, banner].map(|p| compose(&p, 128).unwrap().area(8).unwrap());
    let [round, tile, banner] = areas;
    assert!((122..=126).contains(&round.side()), "{round:?}");
    assert!((113..=117).contains(&tile.side()), "{tile:?}");
    assert!((122..=128).contains(&banner.width), "{banner:?}");
    let shape = banner.width as f64 / banner.height as f64;
    assert!((3.8..=4.2).contains(&shape), "{shape}");
    for area in areas {
        let is_middle = |start, size| (126..=130).contains(&(start * 2 + size));
        assert!(
            is_middle(area.x, area.width) && is_middle(area.y, area.height),
            "{area:?}"
        );
    }
}

#[test]
fn soft_shadows_are_never_cut_off() {
    let shadowed = paint(128, 128, |x, y| match distance(x, y, 64.5) {
        ..40.0 => [220, 40, 40, 255],
        d if d < 60.0 => [0, 0, 0, ((60.0 - d) * 2.0).max(1.0) as u8],
        _ => [0; 4],
    });
    let area = compose(&shadowed, 128).unwrap().area(4).unwrap();
    assert!((120..=128).contains(&area.side()), "{area:?}");
}

#[test]
fn glyphs_drawn_for_one_theme_get_a_plate() {
    let edge = |colour| compose(&circle(64, 20.0, colour), 128).unwrap().pixels[20 * 128 + 64];
    assert!(edge([255; 3])[..3].iter().all(|&c| c < 80) && edge([255; 3])[3] == 255);
    assert!(edge([5; 3])[..3].iter().all(|&c| c > 200) && edge([5; 3])[3] == 255);
    assert_eq!(Plate::of(&circle(64, 20.0, [255, 200, 40])), None);
    // White paper with something written on it can be seen everywhere.
    let paper = paint(
        32,
        32,
        |_, y| if y % 4 == 0 { [0, 0, 0, 255] } else { [255; 4] },
    );
    assert_eq!(Plate::of(&paper), None);
}

#[test]
fn the_frame_explorer_draws_around_small_icons_is_removed() {
    let framed = |strength| {
        paint(256, 256, |x, y| {
            if x.min(y).min(255 - x).min(255 - y) < 5 {
                [255, 255, 255, strength]
            } else if (104..152).contains(&x) && (104..152).contains(&y) {
                [200, 20, 20, 255]
            } else {
                [0; 4]
            }
        })
    };
    let inner = Area {
        x: 104,
        y: 104,
        width: 48,
        height: 48,
    };
    assert_eq!(remove_frame(framed(60)).area(1), Some(inner));
    // A strong border belongs to the picture.
    assert_eq!(remove_frame(framed(255)).area(1).unwrap().side(), 256);
}

#[test]
fn recognises_the_same_picture_at_another_size() {
    let small = paint(32, 32, |x, y| [(x * 8) as u8, (y * 8) as u8, 90, 255]);
    let large = paint(256, 256, |x, y| [x as u8, y as u8, 90, 255]);
    let other = circle(256, 120.0, [20, 200, 60]);
    let [small, large, other] = [small, large, other].map(|p| Signature::of(&p).unwrap());
    assert!(small.is_like(&large));
    assert!(!small.is_like(&other));
}

// ---- The service --------------------------------------------------------------------------------

struct Icons {
    folder: TestFolder,
    service: IconService,
}

impl Icons {
    fn new() -> Self {
        let folder = TestFolder::new();
        let service = IconService::with_grace(&folder.paths(), Duration::ZERO);
        Self { folder, service }
    }

    /// As after a new start of NaRa.
    fn restarted(&self) -> IconService {
        IconService::new(&self.paths())
    }

    fn paths(&self) -> Paths {
        self.folder.paths()
    }

    fn icon(&self, name: &str, red: u8) -> String {
        let picture = circle(64, 30.0, [red, 60, 20]);
        self.folder.write(name, &icon_file_of(&picture, 32, true))
    }

    fn get(&self, entry: &AppEntry, custom: Option<&str>) -> Option<PathBuf> {
        get(&self.service, entry, custom)
    }

    fn files(&self, ending: &str) -> Vec<PathBuf> {
        let files = fs::read_dir(self.paths().icons())
            .into_iter()
            .flatten()
            .flatten();
        let files = files.map(|file| file.path());
        files
            .filter(|file| file.extension().is_some_and(|e| e == ending))
            .collect()
    }
}

fn get(service: &IconService, entry: &AppEntry, custom: Option<&str>) -> Option<PathBuf> {
    let (answer, icon) = mpsc::channel();
    service.get(entry, custom, move |icon| answer.send(icon).unwrap());
    icon.recv_timeout(Duration::from_secs(20)).unwrap()
}

fn app(id: &str, launch: LaunchSpec, icon: Option<&str>) -> AppEntry {
    AppEntry {
        id: id.into(),
        name: id.into(),
        launch,
        kind: EntryKind::App,
        kind_reason: None,
        target_path: None,
        arguments: None,
        working_directory: None,
        aumid: None,
        package_family_name: None,
        publisher: None,
        version: None,
        description: None,
        install_location: None,
        icon_path: icon.map(String::from),
        icon_index: 0,
        auto_category: Category::Other,
        keys: Vec::new(),
        origin_paths: Vec::new(),
        sources: Sources::NONE,
        first_seen: Moment::now(),
        installed_at: None,
    }
}

fn entry(icon: Option<&str>) -> AppEntry {
    started_by(r"C:\No such folder\app.exe", icon)
}

fn started_by(target: &str, icon: Option<&str>) -> AppEntry {
    app("app", LaunchSpec::new(LaunchKind::ShellItem, target), icon)
}

fn picture_in(file: &PathBuf) -> Picture {
    decoder::decode(&fs::read(file).unwrap()).unwrap()
}

#[test]
fn creates_a_png_once_and_finds_it_again() {
    let icons = Icons::new();
    let entry = entry(Some(&icons.icon("a.ico", 200)));
    let path = icons.get(&entry, None).unwrap();
    let picture = picture_in(&path);
    assert_eq!((picture.width, picture.height), (ICON_SIDE, ICON_SIDE));
    let written = || fs::metadata(&path).unwrap().modified().unwrap();
    let first = written();
    assert_eq!(icons.get(&entry, None).as_ref(), Some(&path));
    assert_eq!(get(&icons.restarted(), &entry, None).as_ref(), Some(&path));
    assert_eq!(written(), first);
    assert!(icons.files("tmp").is_empty());
}

#[test]
fn a_file_that_is_only_in_the_cloud_is_not_downloaded_for_its_icon() {
    let icons = Icons::new();
    let icon = icons.icon("cloud.ico", 200);
    let mark = |mark: &str| {
        assert!(
            Command::new("attrib")
                .arg(mark)
                .arg(&icon)
                .status()
                .unwrap()
                .success()
        );
    };
    mark("+o");
    assert_eq!(icons.get(&entry(Some(&icon)), None), None);
    // "No icon" is not remembered either.
    assert!(icons.files("none").is_empty());
    // The user chose this picture.
    assert!(icons.get(&entry(None), Some(&icon)).is_some());
    mark("-o");
    assert!(get(&icons.restarted(), &entry(Some(&icon)), None).is_some());
}

#[test]
fn an_updated_app_gets_a_new_file() {
    let icons = Icons::new();
    let entry = entry(Some(&icons.icon("a.ico", 200)));
    let (first, version) = (icons.get(&entry, None), icons.service.version(&entry, None));
    fs::write(
        icons.icon("a.ico", 90),
        icon_file_of(&circle(48, 20.0, [1, 90, 9]), 32, true),
    )
    .unwrap();
    assert_ne!(icons.service.version(&entry, None), version);
    let second = icons.get(&entry, None);
    assert!(second.is_some() && second != first);
}

#[test]
fn package_updates_are_seen_through_the_version() {
    let icons = Icons::new();
    let app = |version: &str| AppEntry {
        package_family_name: Some("Nara.NoSuchApp_8wekyb3d8bbwe".into()),
        version: Some(version.into()),
        ..app(
            "p",
            LaunchSpec::new(LaunchKind::AppsFolder, "Nara.NoSuchApp_8wekyb3d8bbwe!App"),
            None,
        )
    };
    let key = |version| IconRequest::of(&app(version), 0).key;
    assert_ne!(key("1.0"), key("1.1"));
    assert_eq!(key("1.0"), key("1.0"));
    assert_eq!(icons.get(&app("1.0"), None), None);
}

#[test]
fn an_app_without_an_icon_is_looked_at_once() {
    let icons = Icons::new();
    let entry = started_by(&icons.folder.file("plain.exe"), None);
    // Windows shows the icon for "some program".
    assert_eq!(icons.get(&entry, None), None);
    let notes = icons.files("none");
    assert_eq!(notes.len(), 1);
    let written = || fs::metadata(&notes[0]).unwrap().modified().unwrap();
    let first = written();
    assert_eq!(get(&icons.restarted(), &entry, None), None);
    assert_eq!(written(), first);
}

#[test]
fn a_custom_picture_wins_and_a_broken_one_falls_back() {
    let icons = Icons::new();
    let entry = entry(Some(&icons.icon("own.ico", 200)));
    let own = icons.get(&entry, None);
    let photo = paint(1200, 600, |x, y| [(x / 8) as u8, (y / 4) as u8, 120, 255]);
    let photo = icons.folder.write("photo.png", &photo.to_png().unwrap());
    let custom = icons.get(&entry, Some(&photo));
    assert!(custom.is_some() && custom != own);
    let area = picture_in(&custom.unwrap()).area(8).unwrap();
    let shape = area.width as f64 / area.height as f64;
    assert!((1.9..=2.1).contains(&shape), "{shape}");
    let broken = icons.folder.write("broken.png", b"not a picture");
    for custom in [
        icons.folder.at("missing.png"),
        broken,
        " ".into(),
        "a.png".into(),
    ] {
        assert_eq!(icons.get(&entry, Some(&custom)), own, "{custom}");
    }
}

#[test]
fn simultaneous_requests_share_the_work() {
    let icons = Icons::new();
    let (answer, answers) = mpsc::channel();
    for number in 0..40u8 {
        let icon = icons.icon(&format!("{}.ico", number % 8), number % 8 * 20);
        let answer = answer.clone();
        let get = move |icon: Option<PathBuf>| answer.send(icon.unwrap()).unwrap();
        icons.service.get(&entry(Some(&icon)), None, get);
    }
    drop(answer);
    let answers: Vec<_> = answers.iter().collect();
    assert_eq!(answers.len(), 40);
    // Writing the same file again gives it another time, so there can be a few more than 8.
    let different: HashSet<_> = answers.iter().collect();
    assert_eq!(icons.files("png").len(), different.len());
}

#[test]
fn invalidate_makes_a_new_file_with_a_new_name() {
    let icons = Icons::new();
    let entry = entry(Some(&icons.icon("a.ico", 200)));
    let (first, version) = (
        icons.get(&entry, None).unwrap(),
        icons.service.version(&entry, None),
    );
    icons.service.invalidate(&entry);
    assert!(!first.exists());
    assert_ne!(icons.service.version(&entry, None), version);
    assert_ne!(icons.get(&entry, None).unwrap(), first);
}

#[test]
fn prune_keeps_only_what_is_in_use() {
    let icons = Icons::new();
    let kept = entry(Some(&icons.icon("kept.ico", 200)));
    let gone = entry(Some(&icons.icon("gone.ico", 10)));
    let (custom, unused) = (icons.icon("custom.ico", 120), icons.icon("unused.ico", 160));
    let kept_icon = icons.get(&kept, None).unwrap();
    let gone_icon = icons.get(&gone, None).unwrap();
    let custom_icon = icons.get(&kept, Some(&custom)).unwrap();
    let unused_icon = icons.get(&kept, Some(&unused)).unwrap();
    let foreign = icons.paths().icons().join("readme.txt");
    fs::write(&foreign, "not ours").unwrap();
    let kept = [kept];
    // What was made a moment ago is left alone.
    icons
        .restarted()
        .prune(&kept, std::slice::from_ref(&custom));
    assert!(gone_icon.exists());
    icons.service.prune(&kept, &[custom]);
    assert!(kept_icon.exists() && custom_icon.exists() && foreign.exists());
    assert!(!gone_icon.exists() && !unused_icon.exists());
}

#[test]
fn internet_shortcuts_use_their_icon_file() {
    let icons = Icons::new();
    let icon = icons.icon("game.ico", 200);
    let text = format!("[InternetShortcut]\r\nURL=steam://rungameid/1\r\nIconFile={icon}\r\n");
    let url = icons.folder.write("Game.url", text.as_bytes());
    assert!(icons.get(&started_by(&url, None), None).is_some());
}

// ---- What a shortcut says about its icon was written by whoever made it --------------------------

#[test]
fn the_server_an_icon_names_is_not_asked() {
    for icon in [
        // How web pages write it.
        "//server.invalid/share/x.ico",
        r"\\server.invalid\share\x.ico",
        r"\/server.invalid/share/x.ico",
        r"\??\UNC\server.invalid\share\x.ico",
        r"\\?\UNC\server.invalid\share\x.ico",
        r"\\.\UNC\server.invalid\share\x.ico",
    ] {
        let entry = AppEntry {
            target_path: Some(r"\\server.invalid\share\app.exe".into()),
            ..entry(Some(icon))
        };
        let request = IconRequest::of(&entry, 0);
        assert!(
            !request
                .sources
                .iter()
                .any(|s| s.location.contains("server.invalid")),
            "{icon}"
        );
    }
    // The user's own choice is another matter.
    let custom = IconRequest::custom(r"\\server.invalid\share\x.ico").unwrap();
    assert_eq!(custom.sources.len(), 1);
}

#[test]
fn a_program_the_user_added_from_a_server_keeps_its_icon() {
    let tool = r"\\server.invalid\share\tool.exe";
    let entry = AppEntry {
        target_path: Some(tool.into()),
        ..started_by(tool, None)
    };
    let locations = IconRequest::of(&entry, 0)
        .sources
        .into_iter()
        .map(|s| s.location);
    assert_eq!(locations.collect::<Vec<_>>(), [tool]);
}

#[test]
fn a_shortcut_that_names_a_server_is_recognised() {
    let folder = TestFolder::new();
    for (content, expected) in [
        (
            "URL=https://example.com\nIconFile=//server.invalid/x.ico",
            true,
        ),
        (
            "URL=https://example.com\nIconFile=\\\\server.invalid\\x.ico",
            true,
        ),
        // Windows takes the quotes off.
        (
            "URL=https://example.com\nIconFile=\"\\\\server.invalid\\x.ico\"",
            true,
        ),
        ("URL=file://server.invalid/share/x.exe", true),
        ("URL=file:////server.invalid/share/x.exe", true),
        (r"URL=file:\\server.invalid\share\x.exe", true),
        (r"URL=\\server.invalid\share\x.exe", true),
        ("URL=https://example.com\nIconFile=C:\\x.ico", false),
        (
            "URL=https://example.com\nIconFile=https://example.com/favicon.ico",
            false,
        ),
        ("URL=file:///C:/x.exe", false),
        ("URL=file://C:/x.exe", false),
        ("URL=file:C:/x.exe", false),
    ] {
        let url = folder.write("a.url", format!("[InternetShortcut]\n{content}").as_bytes());
        assert_eq!(names_server(&url), expected, "{content}");
    }
    let link = |icon| LinkWriter {
        target: LinkTarget::Path(r"C:\Windows\notepad.exe"),
        arguments: None,
        working_directory: None,
        description: None,
        icon,
    };
    let far = folder.link_to_server("far", r"\\server.invalid\share\app.exe");
    let icon = folder.link_as("icon", &link(Some((r"\\server.invalid\share\x.ico", 0))));
    let near = folder.link_as("near", &link(None));
    let answers = on_shell_thread(|| [far, icon, near].map(|link| names_server(&link)));
    assert_eq!(answers, [true, true, false]);
}

// ---- This PC ------------------------------------------------------------------------------------

#[test]
fn reads_icons_of_windows_programs() {
    let windows = std::env::var("SystemRoot").unwrap();
    let read = |name: &str, index| {
        let path = format!(r"{windows}\System32\{name}");
        frames::from_program(&path, index).unwrap()
    };
    // Their pictures are in separate files, which only the loader knows about.
    let console = read("cmd.exe", 0).unwrap();
    assert!(console.width >= 48);
    let program = read("imageres.dll", -15).unwrap();
    assert!(Signature::of(&program).unwrap().is_generic());
    assert!(!Signature::of(&console).unwrap().is_generic());
    assert!(read("cmd.exe", 5000).is_none());
    assert!(read("cmd.exe", i32::MIN).is_none());
}

#[test]
fn extracts_the_icon_of_a_packaged_app() {
    let id = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
    let settings = app("s", LaunchSpec::new(LaunchKind::AppsFolder, id), None);
    let icon = Icons::new().get_and_read(&settings);
    assert!((110..=128).contains(&icon.area(8).unwrap().side()));
}

impl Icons {
    fn get_and_read(&self, entry: &AppEntry) -> Picture {
        picture_in(&self.get(entry, None).unwrap())
    }
}
