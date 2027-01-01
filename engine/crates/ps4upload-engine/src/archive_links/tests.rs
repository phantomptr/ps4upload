use super::*;

fn temp(tag: &str) -> PathBuf {
    crate::library::fixture::temp_dir(tag)
}

#[test]
fn parts_and_first_volumes_are_told_by_name() {
    for yes in [
        "a.zip",
        "b.7z",
        "c.rar",
        "c.part1.rar",
        "C.PART01.RAR",
        "x.partial.rar",
        "t.tar.gz",
    ] {
        assert!(is_first_volume(yes) && is_archive_part(yes), "{yes}");
    }
    for part in ["c.part2.rar", "c.part10.rar", "c.r00", "c.S12"] {
        assert!(!is_first_volume(part) && is_archive_part(part), "{part}");
    }
    for no in ["a.pkg", "a.7z.001", "a.txt", "a.run", "a.r1"] {
        assert!(!is_archive_part(no), "{no}");
    }
    assert_eq!(rar_part("My.Game.part03.rar").unwrap().0, "my.game.part");
    assert_eq!(rar_part("My.Game.r07").unwrap().0, "my.game");
}

#[test]
fn only_the_files_a_list_wrote_are_deleted() {
    let dir = temp("links-own");
    let base = dir.join("list");
    std::fs::create_dir_all(base.join("a/b")).unwrap();
    std::fs::write(dir.join("outside.pkg"), b"x").unwrap();
    for f in ["a/b/one.pkg", "a/mine.txt", "two.pkg"] {
        std::fs::write(base.join(f), b"x").unwrap();
    }
    let files = [
        "a/b/one.pkg",
        "two.pkg",
        "gone.pkg",
        "../outside.pkg",
        "/etc/x",
    ];
    assert!(delete_own(&base, &files.map(String::from)));
    assert!(!base.join("a/b").exists() && !base.join("two.pkg").exists());
    assert!(base.join("a/mine.txt").exists(), "someone else's file");
    assert!(dir.join("outside.pkg").exists());
    std::fs::remove_file(base.join("a/mine.txt")).unwrap();
    std::fs::create_dir_all(base.join("a")).unwrap();
    assert!(delete_own(&base, &["a/mine.txt".to_string()]));
    assert!(!base.exists() && dir.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

fn done(name: &str) -> Link {
    Link {
        id: name.to_string(),
        name: Some(name.to_string()),
        status: Status::Done,
        ..Link::default()
    }
}

#[test]
fn downloads_are_sorted_into_archives_and_packages() {
    let names = [
        "G.part2.rar",
        "G.part1.rar",
        "Old.rar",
        "Old.r00",
        "U_0.pkg",
        "U_1.pkg",
        "read.txt",
    ];
    let mut l = List {
        install: true,
        links: names.map(done).into(),
        ..List::default()
    };
    assert!(matches!(l.next(), Next::Plan));
    l.plan();
    let archives: Vec<_> = l.units.iter().map(|u| u.archive.as_deref()).collect();
    assert_eq!(archives, [Some("G.part1.rar"), Some("Old.rar"), None]);
    assert_eq!(l.units[2].files, ["U_0.pkg", "U_1.pkg"]);
    assert_eq!(l.code, None);
    let of = |at: usize| l.units[at].downloads(&l.links).collect::<Vec<_>>();
    assert_eq!(of(0), ["G.part2.rar", "G.part1.rar"]);
    assert_eq!(of(1), ["Old.rar", "Old.r00"]);
    assert_eq!(of(2), ["U_0.pkg", "U_1.pkg"]);
    // A part that comes later goes to its package; a set without its first part is said.
    l.links.push(done("U_2.pkg"));
    l.links.push(done("Other.part2.rar"));
    l.plan();
    assert_eq!(l.units.len(), 3);
    assert_eq!(l.units[2].files, ["U_0.pkg", "U_1.pkg", "U_2.pkg"]);
    assert_eq!(l.code.as_deref(), Some("no_first_part"));
    assert_eq!(l.state(false, false), "failed");
    let mut none = List {
        links: vec![done("read.txt")],
        ..List::default()
    };
    none.plan();
    assert_eq!(none.code.as_deref(), Some("nothing_to_install"));
}

/// What is installed of one is deleted: never the parts of the other, which only share a name.
#[test]
fn a_rar_and_a_set_of_parts_with_the_same_name_are_two() {
    let names = ["Game.rar", "Game.part1.rar", "Game.part2.rar", "Game.r00"];
    let mut l = List {
        links: names.map(done).into(),
        ..List::default()
    };
    l.plan();
    let of = |at: usize| l.units[at].downloads(&l.links).collect::<Vec<_>>();
    assert_eq!(of(0), ["Game.rar", "Game.r00"]);
    assert_eq!(of(1), ["Game.part1.rar", "Game.part2.rar"]);
    // The one does not stand in for the other's first part.
    let mut l = List {
        links: ["Game.rar", "Game.part2.rar"].map(done).into(),
        ..List::default()
    };
    l.plan();
    assert_eq!(l.code.as_deref(), Some("no_first_part"));
}

#[test]
fn a_download_called_like_an_unpacked_file_is_installed_too() {
    let mut l = List {
        links: vec![done("g.zip")],
        ..List::default()
    };
    l.plan();
    l.units[0].files = vec!["a.pkg".to_string()];
    l.links.push(done("a.pkg"));
    l.plan();
    assert_eq!(l.units.len(), 2);
    assert_eq!(l.units[1].files, ["a.pkg"]);
    // And only once.
    l.plan();
    assert_eq!(l.units.len(), 2);
}

/// From the sorting of its downloads to its last package, also while the next archive is unpacked.
#[test]
fn a_list_between_two_packages_is_installing() {
    let links = ArchiveLinks::quick(None);
    let list = |planned, install, of: [Status; 2]| List {
        id: "l".into(),
        console: "10.0.0.5".into(),
        planned,
        install,
        units: of.map(|s| unit("u", s, true, &[])).into(),
        ..List::default()
    };
    let says = |l: List, driven: bool| {
        let mut book = links.book();
        book.drivers.clear();
        if driven {
            book.drivers.insert(l.id.clone());
        }
        book.lists = vec![l];
        drop(book);
        !links.installing_on().is_empty()
    };
    use Status::{Done, Failed, Waiting};
    assert!(says(list(true, true, [Done, Waiting]), true));
    assert!(
        !says(list(true, true, [Done, Waiting]), false),
        "nobody drives it"
    );
    assert!(!says(list(true, true, [Done, Failed]), true));
    assert!(
        !says(list(true, false, [Done, Waiting]), true),
        "only downloads"
    );
    assert!(
        !says(list(false, true, [Done, Waiting]), true),
        "still downloading"
    );
}

/// A package of a test list: its tier, its title and how far it is.
type Pkg = (u8, &'static str, Status);

fn unit(id: &str, status: Status, checked: bool, packages: &[Pkg]) -> Unit {
    let packages = packages.iter().map(|(tier, title, status)| Package {
        tier: *tier,
        title_id: title.to_string(),
        status: *status,
        ..Package::default()
    });
    Unit {
        id: id.to_string(),
        status,
        checked,
        packages: packages.collect(),
        ..Unit::default()
    }
}

#[test]
fn an_update_lets_the_archive_go_first_that_has_or_may_have_its_game() {
    use Status::{Done, Failed, NeedsPassword, Waiting};
    let update: &[Pkg] = &[(1, "T", Waiting)];
    let turn = |units: Vec<Unit>| {
        let list = List {
            install: true,
            planned: true,
            links: vec![done("a.zip")],
            units,
            ..List::default()
        };
        match list.next() {
            Next::Unit(id) => Some(id),
            _ => None,
        }
    };
    let beside = |other: Unit| turn(vec![unit("u", Waiting, true, update), other]);
    let (u, g) = (Some("u".to_string()), Some("g".to_string()));
    // The other archive is not read yet, or is read and has the game.
    assert_eq!(beside(unit("g", Waiting, false, &[])), g);
    assert_eq!(beside(unit("g", Waiting, true, &[(0, "T", Waiting)])), g);
    // It waits for a password: the update waits with it, for a person.
    assert_eq!(beside(unit("g", NeedsPassword, false, &[])), None);
    // The game is in, or is another one, or its archive failed: nothing to wait for.
    assert_eq!(beside(unit("g", Done, true, &[(0, "T", Done)])), u);
    assert_eq!(beside(unit("g", Waiting, true, &[(0, "X", Waiting)])), u);
    assert_eq!(beside(unit("g", Failed, false, &[])), u);
    // Each has the game of the other's update: the first goes on.
    let a = unit("a", Waiting, true, &[(0, "X", Waiting), (1, "T", Waiting)]);
    let b = unit("b", Waiting, true, &[(0, "T", Waiting), (1, "X", Waiting)]);
    assert_eq!(turn(vec![a, b]).as_deref(), Some("a"));
}

/// A file as an engine that stopped leaves it: what ran goes on, and what someone had stopped while
/// it ran stays stopped. A list of a newer engine is kept as it is.
#[test]
fn what_ran_goes_on_after_a_restart_and_what_was_stopped_does_not() {
    let dir = temp("links-read");
    let ran = |id: &str, cancel: bool| json!({ "id": id, "status": "running", "cancel": cancel });
    let list = json!({
        "id": "l", "console": "10.0.0.2", "addr": "10.0.0.2", "added_at_ms": 0, "install": true,
        "folder": "/x", "links": [ran("a", true), ran("b", false)],
        "units": [ran("u", true), ran("v", false)],
    });
    let newer = json!({ "id": "n", "links": "in another form" });
    let stored = json!({ "version": 1, "lists": [list, newer] });
    std::fs::write(dir.join(FILE), stored.to_string()).unwrap();
    let links = ArchiveLinks::quick(Some(&dir));
    {
        let book = links.book();
        let l = &book.lists[0];
        let (stopped, on) = (Status::Cancelled, Status::Waiting);
        assert_eq!([l.links[0].status, l.links[1].status], [stopped, on]);
        assert_eq!([l.units[0].status, l.units[1].status], [stopped, on]);
        assert!(!l.links[0].cancel && !l.units[0].cancel);
    }
    links.save_now();
    let again = std::fs::read_to_string(dir.join(FILE)).unwrap();
    assert!(again.contains("in another form"), "{again}");
    let _ = std::fs::remove_dir_all(&dir);
}
