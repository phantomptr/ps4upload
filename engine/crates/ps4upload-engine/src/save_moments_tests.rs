use super::*;
use crate::library::fixture::sfo;

const NOW: u64 = 1_798_000_000;

fn sfo_raw(key: &str, value: &[u8]) -> Vec<u8> {
    // The fixture takes text only: the value is put in after it.
    let mut b = sfo(&[(key, &"x".repeat(value.len()))]);
    let at = b.len() - value.len() - 1;
    b[at..at + value.len()].copy_from_slice(value);
    b
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([x as u8, y as u8, (x ^ y) as u8])
    }))
    .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
    .unwrap();
    out
}

fn dir(name: &str) -> PathBuf {
    let d = crate::test_tmp::temp_path(format!("ps4up-moment-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn backup(title_dir: &Path, name: &str) -> PathBuf {
    let f = title_dir.join(name);
    std::fs::create_dir_all(f.join("10c8cf6e")).unwrap();
    std::fs::write(f.join("backup.json"), b"{}").unwrap();
    f
}

fn saying(words: &str) -> Moment {
    Moment {
        words: Some(words.into()),
        saved_at: NOW,
        ..Moment::default()
    }
}

#[test]
fn the_games_own_words_are_told_once_each() {
    let says = |pairs: &[(&str, &str)]| words_of(&sfo(pairs), "SAVE0");
    assert_eq!(
        says(&[
            ("MAINTITLE", "Slot 1"),
            ("SUBTITLE", "The  Old\nTown"),
            ("DETAIL", "slot 1")
        ])
        .as_deref(),
        Some("Slot 1 · The Old Town")
    );
    // Only the file's name, or nothing at all.
    assert_eq!(says(&[("MAINTITLE", "save0"), ("DETAIL", " ")]), None);
    assert_eq!(says(&[("TITLE", "Other")]), None);
    let long = "word ".repeat(400);
    let told = says(&[("DETAIL", &long)]).unwrap();
    assert!(told.chars().count() <= WORDS_MAX && told.ends_with('…'));
}

#[test]
fn words_that_are_not_plain_text_are_made_so_or_left_out() {
    let says = |v: &[u8]| words_of(&sfo_raw("SUBTITLE", v), "SAVE0");
    assert_eq!(
        says("a\u{1b}[31mb\r\n\tc \u{202e}live\u{2066}".as_bytes()).as_deref(),
        Some("a [31mb c live")
    );
    // Markup is only text here, and the app shows it as text.
    assert_eq!(
        says(b"<img src=x onerror=alert(1)>").as_deref(),
        Some("<img src=x onerror=alert(1)>")
    );
    // A letter cut in half at the end is dropped; bytes of another encoding are no text.
    assert_eq!(says(b"Caf\xc3").as_deref(), Some("Caf"));
    assert_eq!(says(b"\x83Z\x81[\x83u\x83f\x81[\x83^"), None);
    // Not a details file, or a broken one: nothing, and no panic.
    let whole = sfo(&[("SUBTITLE", "Chapter 1")]);
    for n in 0..whole.len() {
        let _ = words_of(&whole[..n], "SAVE0");
        let mut b = whole.clone();
        b[n] = 0xff;
        let _ = words_of(&b, "SAVE0");
    }
    assert_eq!(words_of(b"<html>", "SAVE0"), None);
}

#[test]
fn a_picture_is_made_small_or_is_none() {
    let kept = small(&png(1920, 1080)).unwrap();
    assert!(kept.starts_with(b"\xff\xd8\xff"));
    let img = image::load_from_memory(&kept).unwrap();
    assert_eq!((img.width(), img.height()), (480, 270));
    assert!(small(&png(228, 128)).is_some());
    for bad in [&b"\x89PNG\r\n\x1a\nnot one"[..], b"<svg/>", b""] {
        assert!(small(bad).is_none());
    }
    // A few bytes that say they are a picture of 60000 x 60000: refused before it is unpacked.
    let mut bomb = png(8, 8);
    bomb[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
    assert!(small(&bomb).is_none());
}

#[test]
fn the_save_written_last_tells_the_backup() {
    let save = |name: &str, mtime, complete| Save {
        name: name.into(),
        size: 1,
        complete,
        mtime,
    };
    let of = |user: &str, saves| TitleSaves {
        user: user.into(),
        title_id: "CUSA00001".into(),
        saves,
        size: 1,
        mtime: None,
    };
    let titles = [
        of(
            "1",
            vec![save("A", Some(5), true), save("HALF", Some(99), false)],
        ),
        of(
            "2",
            vec![
                save("B", Some(7), true),
                save("sce_sdmemory", Some(50), true),
            ],
        ),
        of(
            "3",
            vec![save("sce_bu_B", Some(60), true), save("C", None, true)],
        ),
    ];
    let (user, s) = newest_save(&titles).unwrap();
    assert_eq!((user, s.name.as_str()), ("2", "B"));
    let only = [of("1", vec![save("sce_sdmemory", Some(50), true)])];
    assert_eq!(newest_save(&only).unwrap().1.name, "sce_sdmemory");
    assert!(newest_save(&[]).is_none());
}

#[test]
fn a_screenshot_counts_when_it_was_taken_around_the_save() {
    let shots: Vec<_> = [NOW - 7300, NOW - 3000, NOW - 60, NOW + 500, NOW + 700]
        .iter()
        .map(|at| (format!("/{at}.jpg"), 1, *at))
        .collect();
    let near = |at| shot_near(&shots, at).map(|s| s.2);
    assert_eq!(near(NOW), Some(NOW - 60));
    assert_eq!(near(NOW + 450), Some(NOW + 500));
    assert_eq!(near(NOW + 100_000), None);
    assert_eq!(near(0), None);
}

#[test]
fn moments_are_kept_beside_the_backups_and_go_with_them() {
    let title_dir = dir("beside").join("CUSA00001");
    let [a, b, c] = ["1-auto", "2-auto", "3-auto"].map(|n| backup(&title_dir, n));
    let icon = small(&png(64, 64)).unwrap();
    keep(&a, saying("one"), Some(icon.clone())).unwrap();
    keep(&b, saying("two"), Some(icon)).unwrap();
    keep(&c, saying("three"), small(&png(65, 64))).unwrap();
    let kept = || {
        let mut l: Vec<String> = std::fs::read_dir(title_dir.join(DIR))
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        l.sort();
        l.iter().filter(|n| is_picture(n)).count()
    };
    assert_eq!(kept(), 2, "the same icon is kept once");
    assert_eq!(tell(&a).unwrap().words.as_deref(), Some("one"));
    assert_eq!(tell(&a).unwrap().picture, tell(&b).unwrap().picture);
    // The backup itself has nothing new in it.
    let inside: Vec<_> = std::fs::read_dir(&a).unwrap().collect();
    assert_eq!(inside.len(), 2);

    // An older version removed one, and knows nothing of moments: gone with the next change.
    std::fs::remove_dir_all(&a).unwrap();
    std::fs::remove_dir_all(&c).unwrap();
    forget(&c);
    assert!(tell(&a).is_none() && tell(&c).is_none());
    assert_eq!(
        (tell(&b).unwrap().words.as_deref(), kept()),
        (Some("two"), 1)
    );
    // One that was removed while its moment was looked for gets none.
    keep(&a, saying("late"), None).unwrap();
    assert!(tell(&a).is_none());
    // The last one leaves nothing behind.
    std::fs::remove_dir_all(&b).unwrap();
    forget(&b);
    assert!(!title_dir.join(DIR).exists());
    std::fs::remove_dir_all(title_dir.parent().unwrap()).unwrap();
}

#[test]
fn a_moment_someone_else_wrote_is_checked() {
    let title_dir = dir("written").join("CUSA00001");
    let a = backup(&title_dir, "1-auto");
    let at = title_dir.join(DIR);
    std::fs::create_dir_all(&at).unwrap();
    let write = |v: &str| std::fs::write(at.join("1-auto.json"), v).unwrap();
    write(r#"{"words":"a\u0000\u202eb","picture":"../../../etc/passwd","screenshot":true}"#);
    assert_eq!(
        tell(&a),
        Some(Moment {
            words: Some("a b".into()),
            ..Moment::default()
        })
    );
    for bad in ["", "[1,2]", "{\"words\":5}", "\u{0}"] {
        write(bad);
        assert_eq!(tell(&a), None, "{bad}");
    }
    write(&format!("{{\"words\":\"{}\"}}", "x".repeat(20_000)));
    assert_eq!(tell(&a), None);
    // A broken one does not stop the others.
    let b = backup(&title_dir, "2-auto");
    keep(&b, saying("two"), None).unwrap();
    assert!(tell(&b).is_some());
    std::fs::remove_dir_all(title_dir.parent().unwrap()).unwrap();
}

#[test]
fn only_folders_of_the_lists_have_moments() {
    let dirs = [PathBuf::from("/b"), PathBuf::from("/own/save-backups")];
    let ok = |p: &str| in_the_lists(&dirs, Path::new(p));
    assert!(ok("/b/CUSA00001/20261208-093000-auto"));
    assert!(ok("/own/save-backups/CUSA00001/x-before-restore"));
    assert!(ok("/b/Alex_10000001/CUSA00001 - Game/x-auto"));
    for no in [
        "",
        "/",
        "/b",
        "/b/CUSA00001",
        "/b/photos/x",
        "/c/CUSA00001/x",
        "/b/../c/CUSA00001/x",
        "/b/CUSA00001/x/..",
        "/b/Alex/CUSA00001/x",
        "/b/CUSA00001/x/10c8cf6e",
        "b/CUSA00001/x",
    ] {
        assert!(!ok(no), "{no}");
    }
    assert!(is_picture(&format!("{}.jpg", "0a".repeat(16))));
    for no in ["x.jpg", "../0a.jpg", "backup.json", ""] {
        assert!(!is_picture(no), "{no}");
    }
}
