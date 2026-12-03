use super::*;

#[test]
fn round_trips_files_in_every_archive_format() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["данные.txt", "пустой файл.bin"].map(|name| dir.path().join(name));
    fs::write(&paths[0], "Тестовый текст").unwrap();
    fs::write(&paths[1], []).unwrap();
    for format in [Format::Zip, Format::Sevenz, Format::Tar, Format::Targz] {
        let create = plan_paths(&paths, None, Action::Create { format }).unwrap();
        let archive = prepare(&create, &|| false)
            .unwrap()
            .publish(&create)
            .unwrap()
            .path;
        let extract = plan_paths(&[archive], None, Action::Extract).unwrap();
        let output = prepare(&extract, &|| false)
            .unwrap()
            .publish(&extract)
            .unwrap();
        for input in &paths {
            assert_eq!(
                fs::read(output.path.join(input.file_name().unwrap())).unwrap(),
                fs::read(input).unwrap()
            );
        }
    }
}

#[test]
fn rejects_traversal_and_never_publishes_a_partial_archive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.zip");
    let mut zip = zip::ZipWriter::new(File::create_new(&path).unwrap());
    for name in ["valid.txt", "inside/../../escape.txt"] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"test").unwrap();
    }
    zip.finish().unwrap();
    let plan = plan_paths(&[path], None, Action::Extract).unwrap();
    assert_eq!(
        prepare(&plan, &|| false).err().unwrap().code,
        "archive_path"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    for name in [
        "C:/file.txt",
        "data.txt:stream",
        "sub/COM¹.txt",
        "a/..",
        "dir /x",
        "\\\\server\\share",
    ] {
        assert!(entry_path(name, false).is_err(), "{name}");
    }
}

#[test]
fn rejects_tar_links_and_supports_nested_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested.tar");
    let mut writer = tar::Builder::new(File::create_new(&path).unwrap());
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o644);
    header.set_size(4);
    writer
        .append_data(&mut header, "каталог/вложенный.txt", &b"test"[..])
        .unwrap();
    writer.finish().unwrap();
    drop(writer);
    let extraction = plan_paths(&[path], None, Action::Extract).unwrap();
    let result = prepare(&extraction, &|| false)
        .unwrap()
        .publish(&extraction)
        .unwrap();
    assert_eq!(
        fs::read(result.path.join("каталог/вложенный.txt")).unwrap(),
        b"test"
    );

    let linked = dir.path().join("linked.tar");
    let mut writer = tar::Builder::new(File::create_new(&linked).unwrap());
    let mut header = tar::Header::new_gnu();
    header.set_size(0);
    header.set_entry_type(tar::EntryType::Symlink);
    writer
        .append_link(&mut header, "nested-link", "../outside")
        .unwrap();
    writer.finish().unwrap();
    drop(writer);
    let extraction = plan_paths(&[linked], None, Action::Extract).unwrap();
    assert_eq!(
        prepare(&extraction, &|| false).err().unwrap().code,
        "archive_path"
    );
}
