use super::*;
use image::GenericImageView;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

fn fixture(path: &Path, labels: &[&str]) {
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let font =
        doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let children: Vec<_> = labels.iter().map(|label| {
        let content = Content {operations:vec![
            Operation::new("BT",vec![]),
            Operation::new("Tf",vec![Object::Name(b"F1".to_vec()),18.into()]),
            Operation::new("Td",vec![30.into(),40.into()]),
            Operation::new("Tj",vec![Object::string_literal(*label)]),
            Operation::new("ET",vec![])
        ]}.encode().unwrap();
        let contents = doc.add_object(Stream::new(dictionary! {},content));
        Object::Reference(doc.add_object(dictionary! {
            "Type"=>"Page", "Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),200.into(),300.into()],
            "Resources"=>dictionary! {"Font"=>dictionary! {"F1"=>font}}, "Contents"=>contents,
        }))
    }).collect();
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Count"=>children.len() as u32,"Kids"=>children}.into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

fn run(
    tools: &Tools,
    root: &Path,
    inputs: Vec<PathBuf>,
    action: Action,
) -> Result<Output, Problem> {
    let selection = Selection::default();
    let ids = selection
        .register(&inputs)
        .files
        .iter()
        .map(|file| file.id)
        .collect();
    let plan = plan(
        &selection,
        Request {
            inputs: ids,
            use_saved_directory: true,
            action,
        },
        Some(root),
    )?;
    prepare(tools, &plan, &|| false)?.publish(&plan)
}

#[test]
fn builds_pdf_with_image_page_in_letter_size_without_external_tools() {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("изображение.png");
    image::DynamicImage::new_rgba8(63, 31).save(&input).unwrap();
    let destination = filesystem::directory(root.path()).unwrap();
    let tools = Tools::new(root.path().join("missing"));
    let action = Action::Create {
        paper: PageSize::Letter,
        margin_mm: 15,
    };
    let original = fs::read(&input).unwrap();
    let first = run(&tools, &destination, vec![input.clone()], action.clone()).unwrap();
    let second = run(&tools, &destination, vec![input.clone()], action).unwrap();
    assert_ne!(first.path, second.path);
    let document = Document::load(first.path).unwrap();
    let id = document.get_pages()[&1];
    let size = document
        .get_dictionary(id)
        .unwrap()
        .get(b"MediaBox")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(size[2].as_float().unwrap(), 612.0);
    assert_eq!(size[3].as_float().unwrap(), 792.0);
    assert_eq!(original, fs::read(input).unwrap());
}

#[test]
#[ignore = "requires the verified qpdf and PDFium binaries"]
fn performs_all_pdf_operations_with_real_engines_and_preserves_sources() {
    let engine_dir =
        std::env::var_os("FILEFORGE_PDF_TEST_ENGINES").expect("set FILEFORGE_PDF_TEST_ENGINES");
    let tools = Tools::new(engine_dir.into());
    let availability = tools.availability();
    assert!(availability.qpdf, "{:?}", tools.qpdf());
    assert!(availability.pdfium, "PDFium binding failed");
    let tmp = tempfile::tempdir().unwrap();
    let root = filesystem::directory(tmp.path()).unwrap();
    let a = root.join("Лекции & заметки.pdf");
    let b = root.join("Приложение.pdf");
    fixture(&a, &["Alpha", "Beta", "Gamma"]);
    fixture(&b, &["Delta"]);
    let original_a = fs::read(&a).unwrap();
    let original_b = fs::read(&b).unwrap();
    assert_eq!(tools.metadata(&a).unwrap(), 3);
    let thumbnail = tools.thumbnail(&a, 1).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(thumbnail)
        .unwrap();
    assert_eq!(image::load_from_memory(&bytes).unwrap().height(), 192);
    let pdfium = tools.pdfium().unwrap();
    let text = |path: &Path| {
        let document = render::load(pdfium, path).unwrap();
        document
            .pages()
            .iter()
            .map(|page| page.text().unwrap().all().trim().to_string())
            .collect::<Vec<_>>()
    };

    let merged = run(&tools, &root, vec![b.clone(), a.clone()], Action::Merge).unwrap();
    assert_eq!(text(&merged.path), ["Delta", "Alpha", "Beta", "Gamma"]);

    let edited = run(
        &tools,
        &root,
        vec![a.clone()],
        Action::Organize {
            pages: vec![
                PageEdit {
                    page: 3,
                    rotation: 90,
                },
                PageEdit {
                    page: 1,
                    rotation: 0,
                },
            ],
        },
    )
    .unwrap();
    assert_eq!(text(&edited.path), ["Gamma", "Alpha"]);
    let edited_doc = render::load(pdfium, &edited.path).unwrap();
    let page_bitmap = render::page_image(&edited_doc, 1, 200).unwrap();
    assert!(
        page_bitmap.width() > page_bitmap.height(),
        "rotation should be landscape"
    );

    let extract = run(
        &tools,
        &root,
        vec![a.clone()],
        Action::Extract {
            pages: vec![PageEdit {
                page: 2,
                rotation: 0,
            }],
        },
    )
    .unwrap();
    assert_eq!(text(&extract.path), ["Beta"]);

    let split = run(
        &tools,
        &root,
        vec![a.clone()],
        Action::Split { pages_per_file: 2 },
    )
    .unwrap();
    let mut parts: Vec<_> = fs::read_dir(split.path)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    parts.sort();
    assert_eq!(parts.len(), 2);
    assert_eq!(text(&parts[0]), ["Alpha", "Beta"]);
    assert_eq!(text(&parts[1]), ["Gamma"]);

    let compressed = run(&tools, &root, vec![a.clone()], Action::Compress).unwrap();
    assert_eq!(text(&compressed.path), ["Alpha", "Beta", "Gamma"]);

    for format in [Format::Png, Format::Jpeg] {
        let raster = run(
            &tools,
            &root,
            vec![a.clone()],
            Action::Raster {
                first: 2,
                last: 3,
                format,
                pixels: 600,
            },
        )
        .unwrap();
        assert_eq!(fs::read_dir(&raster.path).unwrap().count(), 2);
        let reader =
            image::ImageReader::open(raster.path.join(format!("page-002.{}", format.extension())))
                .unwrap()
                .with_guessed_format()
                .unwrap();
        assert_eq!(
            reader.format(),
            Some(if format == Format::Png {
                image::ImageFormat::Png
            } else {
                image::ImageFormat::Jpeg
            })
        );
        assert_eq!(reader.decode().unwrap().dimensions(), (400, 600));
    }
    let extracted_text = run(&tools, &root, vec![a.clone()], Action::Text).unwrap();
    assert_eq!(
        fs::read_to_string(extracted_text.path).unwrap(),
        "Alpha\n\x0c\nBeta\n\x0c\nGamma"
    );

    let source = root.join("Снимок.png");
    image::DynamicImage::new_rgb8(90, 30).save(&source).unwrap();
    let output = run(
        &tools,
        &root,
        vec![source],
        Action::Create {
            paper: PageSize::A4,
            margin_mm: 10,
        },
    )
    .unwrap();
    assert_eq!(tools.metadata(&output.path).unwrap(), 1);
    assert_eq!(
        run(&tools, &root, vec![output.path], Action::Text)
            .unwrap_err()
            .code,
        "pdf_no_text"
    );

    let qpdf = tools.qpdf().unwrap();
    let encrypted = root.join("Защищённый.pdf");
    assert_eq!(
        process::run(
            qpdf,
            &[
                a.as_os_str().into(),
                "--encrypt".into(),
                "sample-user".into(),
                "sample-owner".into(),
                "256".into(),
                "--".into(),
                encrypted.clone().into()
            ],
            &|| false
        )
        .unwrap()
        .0,
        0
    );
    assert_eq!(
        tools.metadata(&encrypted).unwrap_err().code,
        "protected_pdf"
    );
    assert_eq!(
        run(&tools, &root, vec![encrypted], Action::Text)
            .unwrap_err()
            .code,
        "protected_pdf"
    );
    let broken = root.join("Повреждённый.pdf");
    fs::write(&broken, b"%PDF-1.7\ncorrupt").unwrap();
    assert_eq!(tools.metadata(&broken).unwrap_err().code, "invalid_pdf");
    let selection = Selection::default();
    let ids = selection
        .register(std::slice::from_ref(&a))
        .files
        .iter()
        .map(|file| file.id)
        .collect();
    let plan = plan(
        &selection,
        Request {
            inputs: ids,
            use_saved_directory: true,
            action: Action::Compress,
        },
        Some(&root),
    )
    .unwrap();
    assert_eq!(
        prepare(&tools, &plan, &|| true).err().unwrap().code,
        "cancelled"
    );
    assert_eq!(fs::read(a).unwrap(), original_a);
    assert_eq!(fs::read(b).unwrap(), original_b);
    assert!(fs::read_dir(root).unwrap().all(|file| !file
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".fileforge-pdf-")));
}
