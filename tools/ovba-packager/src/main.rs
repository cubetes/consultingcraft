mod cfb;
mod compression;
mod ppam;
mod vba;

use ppam::build_addin_package;
use std::fs;
use std::path::PathBuf;
use vba::{build_vba_project_bin, TargetKind};

struct Args {
    target: TargetKind,
    custom_ui: PathBuf,
    icons: PathBuf,
    vba: PathBuf,
    /// The code of `ThisWorkbook`, for Excel.
    workbook: Option<PathBuf>,
    out: PathBuf,
    dylib_path: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut target = None;
    let mut custom_ui = None;
    let mut icons = None;
    let mut vba = None;
    let mut workbook = None;
    let mut out = None;
    let mut dylib_path = None;

    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let val = it.next().ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--target" => {
                target = Some(match val.as_str() {
                    "ppt" => TargetKind::Ppt,
                    "xl" => TargetKind::Xl,
                    other => return Err(format!("unsupported --target: {other}")),
                });
            }
            "--custom-ui" => custom_ui = Some(PathBuf::from(val)),
            "--icons" => icons = Some(PathBuf::from(val)),
            "--vba" => vba = Some(PathBuf::from(val)),
            "--workbook" => workbook = Some(PathBuf::from(val)),
            "--out" => out = Some(PathBuf::from(val)),
            "--dylib-path" => dylib_path = Some(val),
            other => return Err(format!("unknown flag: {other}")),
        }
    }

    Ok(Args {
        target: target.ok_or("missing --target ppt|xl")?,
        custom_ui: custom_ui.ok_or("missing --custom-ui <xml>")?,
        icons: icons.ok_or("missing --icons <dir>")?,
        vba: vba.ok_or("missing --vba <bas>")?,
        workbook,
        out: out.ok_or("missing --out <ppam|xlam>")?,
        dylib_path,
    })
}

fn extract_vb_module_name(src: &str) -> String {
    for line in src.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Attribute VB_Name =") {
            let unquoted = rest.trim().trim_matches('"');
            if !unquoted.is_empty() {
                return unquoted.to_string();
            }
        }
    }
    "CCBootstrap".to_string()
}

/// Ribbon image id, its file under `--icons`, and the file used when that one is missing.
/// Buttons get twice their size in points, 64 or 32 px. Menu pictures are 16 px because PowerPoint for Mac draws a menu item's picture at one point per pixel.
const ICONS: &[(&str, &str, &str)] = &[
    ("ccIconCharts", "ribbon/charts-64.png", "icon-32.png"),
    ("ccIconAgenda", "ribbon/agenda-64.png", "icon-32.png"),
    ("ccIconAgendaSmall", "ribbon/agenda-16.png", "icon-32.png"),
    ("ccIconSectionChapter", "ribbon/section-chapter-16.png", "icon-32.png"),
    ("ccIconSectionSub", "ribbon/section-sub-16.png", "icon-32.png"),
    ("ccIconTheme", "ribbon/theme-64.png", "icon-32.png"),
    ("ccIconLibrary", "ribbon/library-64.png", "icon-32.png"),
    ("ccIconSmartText", "ribbon/smart-text-32.png", "icon-32.png"),
    ("ccIconPentagon", "ribbon/pentagon-32.png", "icon-32.png"),
    ("ccIconSmartConnector", "ribbon/smart-connector-32.png", "icon-32.png"),
    ("ccIconSmartTable", "ribbon/smart-table-32.png", "icon-32.png"),
    ("ccIconHarvey", "ribbon/harvey-32.png", "icon-32.png"),
    ("ccIconCheckbox", "ribbon/checkbox-32.png", "icon-32.png"),
    ("ccIconLineStyle", "ribbon/line-style-32.png", "icon-32.png"),
    ("ccIconDataLinks", "ribbon/data-links-32.png", "icon-32.png"),
    ("ccIconDatasheet", "ribbon/datasheet-32.png", "icon-32.png"),
    ("ccIconExcelLink", "ribbon/excel-link-32.png", "icon-32.png"),
    ("ccIconExternalData", "ribbon/external-data-32.png", "icon-32.png"),
    ("ccIconLinkedSlide", "ribbon/linked-slide-32.png", "icon-32.png"),
    ("ccIconTextField", "ribbon/text-field-32.png", "icon-32.png"),
    ("ccIconSymbol", "ribbon/symbol-32.png", "icon-32.png"),
    ("ccIconSameWidth", "ribbon/same-width-32.png", "icon-32.png"),
    ("ccIconSameHeight", "ribbon/same-height-32.png", "icon-32.png"),
    ("ccIconSameSize", "ribbon/same-size-32.png", "icon-32.png"),
    ("ccIconAlignLeft", "ribbon/align-left-32.png", "icon-32.png"),
    ("ccIconAlignCenter", "ribbon/align-center-32.png", "icon-32.png"),
    ("ccIconAlignRight", "ribbon/align-right-32.png", "icon-32.png"),
    ("ccIconAlignTop", "ribbon/align-top-32.png", "icon-32.png"),
    ("ccIconAlignMiddle", "ribbon/align-middle-32.png", "icon-32.png"),
    ("ccIconAlignBottom", "ribbon/align-bottom-32.png", "icon-32.png"),
    ("ccIconDistributeAcross", "ribbon/distribute-across-32.png", "icon-32.png"),
    ("ccIconDistributeDown", "ribbon/distribute-down-32.png", "icon-32.png"),
    ("ccIconFitText", "ribbon/fit-text-32.png", "icon-32.png"),
    ("ccIconSwap", "ribbon/swap-32.png", "icon-32.png"),
    ("ccIconReplaceFont", "ribbon/replace-font-32.png", "icon-32.png"),
    ("ccIconScale", "ribbon/scale-32.png", "icon-32.png"),
    ("ccIconSmartPainter", "ribbon/smart-painter-32.png", "icon-32.png"),
    ("ccIconColorFill", "ribbon/color-fill-16.png", "icon-32.png"),
    ("ccIconCleanUp", "ribbon/clean-up-64.png", "icon-32.png"),
    ("ccIconCheck", "ribbon/check-32.png", "icon-32.png"),
    ("ccIconCite", "ribbon/cite-32.png", "icon-32.png"),
    ("ccIconCiteAdd", "ribbon/cite-add-32.png", "icon-32.png"),
    ("ccIconDecimal", "ribbon/decimal-32.png", "icon-32.png"),
    ("ccIconLanguage", "ribbon/language-32.png", "icon-32.png"),
    ("ccIconSend", "ribbon/send-32.png", "icon-32.png"),
    ("ccIconSave", "ribbon/save-32.png", "icon-32.png"),
    ("ccIconVideo", "ribbon/video-32.png", "icon-32.png"),
    ("ccIconHelp", "ribbon/help-32.png", "icon-32.png"),
    ("ccIconTips", "ribbon/tips-32.png", "icon-32.png"),
    ("ccIconAbout", "ribbon/about-32.png", "icon-32.png"),
    ("ccIconPower", "ribbon/power-32.png", "icon-32.png"),
    ("ccIconTraining", "ribbon/training-32.png", "icon-32.png"),
    ("ccIconLookHouse", "ribbon/look-house-16.png", "icon-32.png"),
    ("ccIconLookDeepBlue", "ribbon/look-deep-blue-16.png", "icon-32.png"),
    ("ccIconLookForest", "ribbon/look-forest-16.png", "icon-32.png"),
    ("ccIconLookCrimson", "ribbon/look-crimson-16.png", "icon-32.png"),
    ("ccIconLookGarnet", "ribbon/look-garnet-16.png", "icon-32.png"),
    ("ccIconLookSlate", "ribbon/look-slate-16.png", "icon-32.png"),
    ("ccIconLookOwn", "ribbon/look-own-16.png", "icon-32.png"),
    ("ccIconChartStackedCol", "ribbon/chart-stacked-col-16.png", "icon-32.png"),
    ("ccIconChartStackedBar", "ribbon/chart-stacked-bar-16.png", "icon-32.png"),
    ("ccIconChartStacked100Col", "ribbon/chart-stacked100-col-16.png", "icon-32.png"),
    ("ccIconChartStacked100Bar", "ribbon/chart-stacked100-bar-16.png", "icon-32.png"),
    ("ccIconChartClusteredCol", "ribbon/chart-clustered-col-16.png", "icon-32.png"),
    ("ccIconChartClusteredBar", "ribbon/chart-clustered-bar-16.png", "icon-32.png"),
    ("ccIconChartLine", "ribbon/chart-line-16.png", "icon-32.png"),
    ("ccIconChartLineCombo", "ribbon/chart-line-combo-16.png", "icon-32.png"),
    ("ccIconChartArea", "ribbon/chart-area-16.png", "icon-32.png"),
    ("ccIconChartWaterfall", "ribbon/chart-waterfall-16.png", "icon-32.png"),
    ("ccIconChartMekko", "ribbon/chart-mekko-16.png", "icon-32.png"),
    ("ccIconChartPie", "ribbon/chart-pie-16.png", "icon-32.png"),
    ("ccIconChartDoughnut", "ribbon/chart-doughnut-16.png", "icon-32.png"),
    ("ccIconChartScatter", "ribbon/chart-scatter-16.png", "icon-32.png"),
    ("ccIconChartBubble", "ribbon/chart-bubble-16.png", "icon-32.png"),
    ("ccIconChartGantt", "ribbon/chart-gantt-16.png", "icon-32.png"),
    ("ccIconChartForest", "ribbon/chart-forest-16.png", "icon-32.png"),
    ("ccIconChartKm", "ribbon/chart-km-16.png", "icon-32.png"),
    ("ccIconChartMap", "ribbon/chart-map-16.png", "icon-32.png"),
    ("ccIconAxisValue", "ribbon/axis-value-16.png", "icon-32.png"),
    ("ccIconAxisLegend", "ribbon/axis-legend-16.png", "icon-32.png"),
    ("ccIconAxisSameScale", "ribbon/axis-same-scale-16.png", "icon-32.png"),
    ("ccIconDecoCagr", "ribbon/deco-cagr-16.png", "icon-32.png"),
    ("ccIconDecoDiff", "ribbon/deco-diff-16.png", "icon-32.png"),
    ("ccIconDecoSeriesDiff", "ribbon/deco-series-diff-16.png", "icon-32.png"),
    ("ccIconDecoValueLine", "ribbon/deco-value-line-16.png", "icon-32.png"),
    ("ccIconDecoBracket", "ribbon/deco-bracket-16.png", "icon-32.png"),
    ("ccIconDecoSeriesBracket", "ribbon/deco-series-bracket-16.png", "icon-32.png"),
    ("ccIconDecoAxisBreak", "ribbon/deco-axis-break-16.png", "icon-32.png"),
    ("ccIconParts", "ribbon/parts-64.png", "icon-32.png"),
    ("ccIconPartTitle", "ribbon/part-title-16.png", "icon-32.png"),
    ("ccIconPartTracker", "ribbon/part-tracker-16.png", "icon-32.png"),
    ("ccIconPartSticker", "ribbon/part-sticker-16.png", "icon-32.png"),
    ("ccIconPartHeading", "ribbon/part-heading-16.png", "icon-32.png"),
    ("ccIconPartCallout", "ribbon/part-callout-16.png", "icon-32.png"),
    ("ccIconPartTakeawayBox", "ribbon/part-takeaway-box-16.png", "icon-32.png"),
    ("ccIconPartTakeawayColumn", "ribbon/part-takeaway-column-16.png", "icon-32.png"),
    ("ccIconPartSource", "ribbon/part-source-16.png", "icon-32.png"),
    ("ccIconPartSubtitle", "ribbon/part-subtitle-16.png", "icon-32.png"),
    ("ccIconPartMarker", "ribbon/part-marker-16.png", "icon-32.png"),
    ("ccIconPartFrame", "ribbon/part-frame-16.png", "icon-32.png"),
    ("ccIconPartOval", "ribbon/part-oval-16.png", "icon-32.png"),
    ("ccIconSlides", "ribbon/slides-64.png", "icon-32.png"),
    ("ccIconSlideTitle", "ribbon/slide-title-16.png", "icon-32.png"),
    ("ccIconSlideTable", "ribbon/slide-table-16.png", "icon-32.png"),
    ("ccIconSlideChart", "ribbon/slide-chart-16.png", "icon-32.png"),
    ("ccIconSlideChartTakeaway", "ribbon/slide-chart-takeaway-16.png", "icon-32.png"),
    ("ccIconSlideTwoColumns", "ribbon/slide-two-columns-16.png", "icon-32.png"),
    ("ccIconSlideThreeColumns", "ribbon/slide-three-columns-16.png", "icon-32.png"),
    ("ccIconSlideTwoCharts", "ribbon/slide-two-charts-16.png", "icon-32.png"),
    ("ccIconSlideFourCharts", "ribbon/slide-four-charts-16.png", "icon-32.png"),
    ("ccIconSlideFromTo", "ribbon/slide-from-to-16.png", "icon-32.png"),
    ("ccIconSlideSummary", "ribbon/slide-summary-16.png", "icon-32.png"),
    ("ccIconHighlight", "ribbon/highlight-16.png", "icon-32.png"),
    ("ccIconDiagrams", "ribbon/diagrams-64.png", "icon-32.png"),
    ("ccIconDiagramWheel", "ribbon/diagram-wheel-16.png", "icon-32.png"),
    ("ccIconDiagramLoop", "ribbon/diagram-loop-16.png", "icon-32.png"),
    ("ccIconDiagramRoute", "ribbon/diagram-route-16.png", "icon-32.png"),
    ("ccIconDiagramHub", "ribbon/diagram-hub-16.png", "icon-32.png"),
    ("ccIconDiagramCluster", "ribbon/diagram-cluster-16.png", "icon-32.png"),
    ("ccIconDiagramCards", "ribbon/diagram-cards-16.png", "icon-32.png"),
    ("ccIconDiagramRibbons", "ribbon/diagram-ribbons-16.png", "icon-32.png"),
    ("ccIconDiagramBoard", "ribbon/diagram-board-16.png", "icon-32.png"),
    ("ccIconDiagramLayers", "ribbon/diagram-layers-16.png", "icon-32.png"),
    ("ccIconDiagramJigsaw", "ribbon/diagram-jigsaw-16.png", "icon-32.png"),
    ("ccIconDiagramCogs", "ribbon/diagram-cogs-16.png", "icon-32.png"),
    ("ccIconDiagramMeters", "ribbon/diagram-meters-16.png", "icon-32.png"),
    ("ccIconDiagramStreams", "ribbon/diagram-streams-16.png", "icon-32.png"),
    ("ccIconDiagramOverlaps", "ribbon/diagram-overlaps-16.png", "icon-32.png"),
];

/// The same for the ribbon of Excel.
const XL_ICONS: &[(&str, &str, &str)] = &[
    ("ccIconXlCreateChart", "ribbon/xl-create-chart-64.png", "icon-32.png"),
    ("ccIconXlUpdateChart", "ribbon/xl-update-chart-64.png", "icon-32.png"),
];

/// Excel keeps code with the workbook and with each of its sheets, and an add-in has one of each.
fn excel_documents(workbook_code: &str) -> [(&'static str, String); 2] {
    const SHEET: &str = "Attribute VB_Name = \"Sheet1\"\n\
        Attribute VB_Base = \"0{00020820-0000-0000-C000-000000000046}\"\n\
        Attribute VB_GlobalNameSpace = False\n\
        Attribute VB_Creatable = False\n\
        Attribute VB_PredeclaredId = True\n\
        Attribute VB_Exposed = True\n\
        Attribute VB_TemplateDerived = False\n\
        Attribute VB_Customizable = True\n";
    [("ThisWorkbook", workbook_code.to_string()), ("Sheet1", SHEET.to_string())]
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let custom_ui_xml = fs::read(&args.custom_ui)
        .map_err(|e| format!("read {}: {e}", args.custom_ui.display()))?;
    let mut vba_src = fs::read_to_string(&args.vba)
        .map_err(|e| format!("read {}: {e}", args.vba.display()))?;

    if let Some(dylib) = &args.dylib_path {
        vba_src = vba_src.replace("__CC_HOST_DYLIB_PATH__", dylib);
    }
    let module_name = extract_vb_module_name(&vba_src);

    let wanted = if args.target == TargetKind::Ppt { ICONS } else { XL_ICONS };
    let mut loaded_icons: Vec<(&str, Vec<u8>)> = Vec::with_capacity(wanted.len());
    for (id, primary_rel, fallback_rel) in wanted {
        let primary = args.icons.join(primary_rel);
        let fallback = args.icons.join(fallback_rel);
        let path = if primary.exists() { primary } else { fallback };
        let bytes = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        loaded_icons.push((id, bytes));
    }
    let icon_refs: Vec<(&str, &[u8])> = loaded_icons
        .iter()
        .map(|(id, bytes)| (*id, bytes.as_slice()))
        .collect();

    let documents = match args.target {
        TargetKind::Ppt => Vec::new(),
        TargetKind::Xl => {
            let path = args.workbook.ok_or("missing --workbook <cls>")?;
            let code = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            excel_documents(&code).into()
        }
    };
    let vba_bin = build_vba_project_bin("CCAddIn", &module_name, &vba_src, &documents, args.target)?;
    let package = build_addin_package(args.target, &custom_ui_xml, &icon_refs, &vba_bin)?;

    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
    }
    fs::write(&args.out, &package)
        .map_err(|e| format!("write {}: {e}", args.out.display()))?;
    println!(
        "Built {} ({} bytes, vbaProject.bin={} bytes, module={module_name})",
        args.out.display(),
        package.len(),
        vba_bin.len()
    );
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("ovba-packager error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cfb::reader::CfbReader;
    use cfb::CFB_SIGNATURE;
    use compression::{compress_ovba, decompress_ovba};
    use std::collections::BTreeSet;
    use std::io::{Cursor, Read};
    use vba::normalize_module_source;
    use zip::ZipArchive;

    /// A picture that is not in the list is not packed, and PowerPoint does not find it.
    #[test]
    fn the_ribbon_and_the_list_name_the_same_pictures() {
        let ribbon = include_str!("../../../macos/ribbon/customUI14.xml");
        let used: BTreeSet<&str> = ribbon.split("image=\"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        assert_eq!(used, ICONS.iter().map(|icon| icon.0).collect());
    }

    #[test]
    fn ovba_compression_round_trips_edge_cases() {
        let mut multi_chunk = Vec::new();
        for i in 0..350 {
            multi_chunk.extend_from_slice(format!("Public Sub Demo_{i}()\r\n  Call Hook_{i}(Application)\r\nEnd Sub\r\n").as_bytes());
        }
        let mut raw_fallback = vec![0u8; 4096];
        let mut rng = 0x1234_5678u32;
        for b in &mut raw_fallback {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (rng >> 24) as u8;
        }
        let cases: Vec<Vec<u8>> = vec![
            vec![],
            b"x".to_vec(),
            b"AAAAAAAAAAAAAAAAAAAA".to_vec(),
            b"Attribute VB_Name = \"CCBootstrap\"\r\nOption Explicit\r\n".to_vec(),
            "abcd".repeat(1024).into_bytes(),
            multi_chunk,
            raw_fallback,
        ];
        for (idx, input) in cases.iter().enumerate() {
            let compressed = compress_ovba(input);
            let recovered = decompress_ovba(&compressed)
                .unwrap_or_else(|e| panic!("case {idx} failed: {e}"));
            assert_eq!(&recovered, input, "case {idx} mismatch");
        }
        assert!(decompress_ovba(&[0x00, 0x00]).is_err());
    }

    #[test]
    fn vba_project_bin_cfb_round_trips_exact_bas_source() {
        let sample_bas = "Attribute VB_Name = \"CCBootstrap\"\nOption Explicit\nPublic Sub Auto_Open()\n    On Error Resume Next\nEnd Sub\n";
        let bin = build_vba_project_bin("CCAddIn", "CCBootstrap", sample_bas, &[], TargetKind::Ppt).unwrap();
        assert_eq!(&bin[0..8], &CFB_SIGNATURE);

        let reader = CfbReader::parse(&bin).unwrap();
        let project = String::from_utf8(reader.verify_rbt_and_read(&["PROJECT"]).unwrap()).unwrap();
        assert!(project.contains("Name=\"CCAddIn\""));
        assert!(project.contains("Module=CCBootstrap"));

        let pwm = reader.verify_rbt_and_read(&["PROJECTwm"]).unwrap();
        assert!(pwm.starts_with(b"CCBootstrap\0"));

        let hdr = reader.verify_rbt_and_read(&["VBA", "_VBA_PROJECT"]).unwrap();
        assert_eq!(hdr, vec![0xCC, 0x61, 0xFF, 0xFF, 0x00, 0x00, 0x00]);

        let dir_raw = decompress_ovba(&reader.verify_rbt_and_read(&["VBA", "dir"]).unwrap()).unwrap();
        assert!(dir_raw.windows(7).any(|w| w == b"CCAddIn"));
        assert!(dir_raw.windows(11).any(|w| w == b"CCBootstrap"));

        let mod_raw = decompress_ovba(&reader.verify_rbt_and_read(&["VBA", "CCBootstrap"]).unwrap()).unwrap();
        assert_eq!(
            String::from_utf8(mod_raw).unwrap(),
            normalize_module_source("CCBootstrap", sample_bas)
        );
    }

    #[test]
    fn ppam_package_contains_required_entries_and_valid_png_and_cfb() {
        let fake_png = [137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 0];
        let vba_bin = build_vba_project_bin("CCAddIn", "CCBootstrap", "Public Sub Auto_Open()\nEnd Sub\n", &[], TargetKind::Ppt).unwrap();
        let custom_ui = br#"<customUI xmlns="http://schemas.microsoft.com/office/2009/07/customui"/>"#;
        let icons = vec![
            ("ccIconBrand", fake_png.as_slice()),
            ("ccIconCharts", fake_png.as_slice()),
        ];
        let ppam = build_addin_package(TargetKind::Ppt, custom_ui, &icons, &vba_bin).unwrap();

        let mut zip = ZipArchive::new(Cursor::new(ppam)).unwrap();
        for required in [
            "[Content_Types].xml",
            "_rels/.rels",
            "customUI/customUI14.xml",
            "customUI/_rels/customUI14.xml.rels",
            "customUI/images/ccIconBrand.png",
            "customUI/images/ccIconCharts.png",
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "ppt/vbaProject.bin",
            "ppt/slideMasters/slideMaster1.xml",
            "ppt/slideLayouts/slideLayout1.xml",
            "ppt/theme/theme1.xml",
        ] {
            assert!(zip.by_name(required).is_ok(), "missing {required}");
        }

        let mut img = Vec::new();
        zip.by_name("customUI/images/ccIconBrand.png").unwrap().read_to_end(&mut img).unwrap();
        assert_eq!(&img[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        let mut vba_out = Vec::new();
        zip.by_name("ppt/vbaProject.bin").unwrap().read_to_end(&mut vba_out).unwrap();
        assert_eq!(&vba_out[0..8], &CFB_SIGNATURE);
    }

    #[test]
    fn the_excel_ribbon_and_its_list_name_the_same_pictures() {
        let ribbon = include_str!("../../../macos/ribbon/customUI14.excel.xml");
        let used: BTreeSet<&str> = ribbon.split("image=\"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        assert_eq!(used, XL_ICONS.iter().map(|icon| icon.0).collect());
    }

    #[test]
    fn an_excel_project_has_the_workbook_and_its_sheet_as_document_modules() {
        let code = "Attribute VB_Name = \"ThisWorkbook\"\nPublic Sub CC_Watch()\nEnd Sub\n";
        let documents = excel_documents(code);
        let bin = build_vba_project_bin("CCAddIn", "CCExcel", "Public Sub Auto_Open()\nEnd Sub\n", &documents, TargetKind::Xl).unwrap();
        let reader = CfbReader::parse(&bin).unwrap();
        let project = String::from_utf8(reader.verify_rbt_and_read(&["PROJECT"]).unwrap()).unwrap();
        assert!(project.contains("Document=ThisWorkbook/&H00000000\r\n"), "{project}");
        assert!(project.contains("Document=Sheet1/&H00000000\r\n"), "{project}");
        assert!(project.contains("Module=CCExcel\r\n"), "{project}");
        for (name, has) in [("ThisWorkbook", "CC_Watch"), ("Sheet1", "{00020820-0000-0000-C000-000000000046}"), ("CCExcel", "Auto_Open")] {
            let source = String::from_utf8(decompress_ovba(&reader.verify_rbt_and_read(&["VBA", name]).unwrap()).unwrap()).unwrap();
            assert!(source.contains(&format!("Attribute VB_Name = \"{name}\"")) && source.contains(has), "{name}: {source}");
        }
        let dir = decompress_ovba(&reader.verify_rbt_and_read(&["VBA", "dir"]).unwrap()).unwrap();
        // PROJECTMODULES says how many there are.
        assert!(dir.windows(8).any(|w| w == [0x0F, 0, 2, 0, 0, 0, 3, 0]), "three modules");
        // MODULETYPE: two documents and one procedural module.
        assert_eq!(dir.windows(6).filter(|w| *w == [0x22, 0, 0, 0, 0, 0]).count(), 2);
    }

    #[test]
    fn xlam_package_holds_a_hidden_workbook_with_the_macros_and_the_ribbon() {
        let fake_png = [137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 0];
        let vba_bin = build_vba_project_bin("CCAddIn", "CCExcel", "Public Sub Auto_Open()\nEnd Sub\n", &excel_documents(""), TargetKind::Xl).unwrap();
        let icons = [("ccIconXlCreateChart", fake_png.as_slice())];
        let xlam = build_addin_package(TargetKind::Xl, b"<customUI/>", &icons, &vba_bin).unwrap();
        let mut zip = ZipArchive::new(Cursor::new(xlam)).unwrap();
        let mut text = |name: &str| {
            let mut out = String::new();
            zip.by_name(name).unwrap_or_else(|_| panic!("missing {name}")).read_to_string(&mut out).unwrap();
            out
        };
        assert!(text("[Content_Types].xml").contains("application/vnd.ms-excel.addin.macroEnabled.main+xml"));
        assert!(text("_rels/.rels").contains("xl/workbook.xml") && text("_rels/.rels").contains("customUI/customUI14.xml"));
        assert!(text("xl/workbook.xml").contains("codeName=\"ThisWorkbook\""));
        assert!(text("xl/worksheets/sheet1.xml").contains("codeName=\"Sheet1\""));
        assert!(text("xl/_rels/workbook.xml.rels").contains("vbaProject.bin"));
        assert!(text("customUI/_rels/customUI14.xml.rels").contains("ccIconXlCreateChart"));
        for part in ["xl/styles.xml", "xl/theme/theme1.xml"] {
            text(part);
        }
        for part in ["xl/vbaProject.bin", "customUI/customUI14.xml", "customUI/images/ccIconXlCreateChart.png"] {
            assert!(zip.by_name(part).is_ok(), "missing {part}");
        }
    }

    #[test]
    fn custom_ui_icons_all_registered_in_rels_and_zip() {
        let xml = include_str!("../../../macos/ribbon/customUI14.xml");
        let fake_png = [137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 0];
        let icons: Vec<(&str, &[u8])> = ICONS.iter().map(|(id, _, _)| (*id, fake_png.as_slice())).collect();
        let vba_bin = build_vba_project_bin("CCAddIn", "CCBootstrap", "Public Sub Auto_Open()\nEnd Sub\n", &[], TargetKind::Ppt).unwrap();
        let ppam = build_addin_package(TargetKind::Ppt, xml.as_bytes(), &icons, &vba_bin).unwrap();
        let mut zip = ZipArchive::new(Cursor::new(ppam)).unwrap();

        let mut rels = String::new();
        zip.by_name("customUI/_rels/customUI14.xml.rels").unwrap().read_to_string(&mut rels).unwrap();

        let mut search = xml;
        while let Some(pos) = search.find("image=\"") {
            let rest = &search[pos + 7..];
            let end = rest.find('"').expect("unterminated image attribute");
            let img_id = &rest[..end];
            assert!(rels.contains(&format!("Id=\"{img_id}\"")), "missing rel for {img_id}");
            let entry = format!("customUI/images/{img_id}.png");
            assert!(zip.by_name(&entry).is_ok(), "missing zip entry {entry}");
            search = &rest[end + 1..];
        }
    }
}
