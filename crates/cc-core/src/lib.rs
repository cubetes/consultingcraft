pub mod agenda;
pub mod connectors;
pub mod decimals;
pub mod ffi;
pub mod geometry;
pub mod indicators;
pub mod math;
pub mod mlr;
pub mod ocr;
pub mod ooxml;
pub mod smartgrid;
pub mod storyline;

#[cfg(test)]
mod tests {
    use super::connectors::{route_connector, ConnectorStyle, PortSide};
    use super::ffi::{
        cc_free_string, cc_indicator_cycle_json, cc_reconstruct_chart_json,
        cc_route_connector_json, cc_snap_guides_json,
    };
    use super::geometry::{compute_handle_resize, compute_snap_guides, scale_rect_proportional, Rect, ResizeHandle};
    use super::indicators::{harvey_wedge_svg_path, CheckboxState, IndicatorState};
    use super::ocr::{reconstruct_chart_from_ocr, DetectedRect, OcrTextBox};
    use super::ooxml::{
        assert_no_xxe, assert_safe_entry_path, sanitize_pptx_bytes, SanitizeOptions,
    };
    use std::ffi::{CStr, CString};
    use std::io::{Cursor, Read, Write};
    use zip::write::SimpleFileOptions;
    use zip::{ZipArchive, ZipWriter};

    fn slide_16_9() -> Rect {
        Rect { id: "slide".into(), left: 0.0, top: 0.0, width: 960.0, height: 540.0 }
    }

    #[test]
    fn snap_guides_aligns_to_sibling_edge_and_equal_spacing() {
        let a = Rect { id: "a".into(), left: 100.0, top: 100.0, width: 100.0, height: 60.0 };
        let b = Rect { id: "b".into(), left: 240.0, top: 100.0, width: 100.0, height: 60.0 };
        // Gap between a and b is 40pt; moving starts near 380 + 3pt
        let moving = Rect { id: "c".into(), left: 383.0, top: 102.0, width: 100.0, height: 60.0 };
        let res = compute_snap_guides(&moving, &[a, b], &slide_16_9(), 6.0);
        assert!((res.snapped.left - 380.0).abs() < 1e-6);
        assert!((res.snapped.top - 100.0).abs() < 1e-6);
        assert_eq!(res.guides.len(), 2);
    }

    /// Whoever changes the size of a chart asks with a rectangle that has no width.
    #[test]
    fn an_edge_in_the_hand_catches_on_both_edges_of_another_box() {
        let other = Rect { id: "a".into(), left: 240.0, top: 100.0, width: 100.0, height: 60.0 };
        for (x, wanted) in [(243.0, 240.0), (336.0, 340.0)] {
            let edge = Rect { id: "moving".into(), left: x, top: 300.0, width: 0.0, height: 80.0 };
            let res = compute_snap_guides(&edge, std::slice::from_ref(&other), &slide_16_9(), 6.0);
            assert_eq!((res.dx, res.dy, res.guides.len()), (wanted - x, 0.0, 1));
            assert_eq!((res.guides[0].position, res.guides[0].start, res.guides[0].end), (wanted, 100.0, 380.0));
        }
    }

    #[test]
    fn handle_resize_respects_aspect_ratio_and_min_size() {
        let r = Rect { id: "box".into(), left: 50.0, top: 50.0, width: 200.0, height: 100.0 };
        let resized = compute_handle_resize(&r, ResizeHandle::Se, 40.0, 10.0, true);
        assert!((resized.width / resized.height - 2.0).abs() < 1e-6);
        let tiny = compute_handle_resize(&r, ResizeHandle::Se, -500.0, -500.0, false);
        assert!(tiny.width >= 4.0 && tiny.height >= 4.0);
        let scaled = scale_rect_proportional(&r, 1.5, 50.0, 50.0);
        assert!((scaled.width - 300.0).abs() < 1e-6);
        assert!((scaled.height - 150.0).abs() < 1e-6);
    }

    #[test]
    fn orthogonal_connector_routes_around_obstacle() {
        let src = Rect { id: "s".into(), left: 100.0, top: 200.0, width: 100.0, height: 60.0 };
        let tgt = Rect { id: "t".into(), left: 400.0, top: 200.0, width: 100.0, height: 60.0 };
        let obs = Rect { id: "o".into(), left: 260.0, top: 180.0, width: 80.0, height: 100.0 };
        let routed = route_connector(&src, &tgt, &[obs.clone()], ConnectorStyle::Orthogonal, 12.0);
        // From East to West it would take four bends, and PowerPoint's elbow has two there.
        assert_eq!((routed.start_port, routed.end_port), (PortSide::North, PortSide::North));
        assert!(routed.waypoints.len() >= 4);
        for seg in routed.waypoints.windows(2) {
            let is_h = (seg[0].y - seg[1].y).abs() < 0.01;
            let is_v = (seg[0].x - seg[1].x).abs() < 0.01;
            assert!(is_h || is_v, "segment must be orthogonal: {seg:?}");
            let mid_x = (seg[0].x + seg[1].x) * 0.5;
            let mid_y = (seg[0].y + seg[1].y) * 0.5;
            assert!(!obs.contains_point(mid_x, mid_y), "connector cut through obstacle");
        }
    }

    #[test]
    fn harvey_ball_custom_segments_cycle_and_swap() {
        let h = IndicatorState::parse_harvey_tag("3/6");
        assert_eq!(h, IndicatorState::HarveyBall { filled: 3, segments: 6 });
        assert_eq!(h.cycle(), IndicatorState::HarveyBall { filled: 4, segments: 6 });
        let swapped = IndicatorState::HarveyBall { filled: 6, segments: 6 }.swap_type(6);
        assert_eq!(swapped, IndicatorState::Checkbox { state: CheckboxState::Checked });
        let back = swapped.swap_type(8);
        assert_eq!(back, IndicatorState::HarveyBall { filled: 8, segments: 8 });
        assert_eq!(h.with_segments(12), IndicatorState::HarveyBall { filled: 6, segments: 12 });
        assert_eq!(h.with_segments(99), IndicatorState::HarveyBall { filled: 6, segments: 12 });
        assert_eq!(IndicatorState::harvey(1, 12).with_segments(2), IndicatorState::HarveyBall { filled: 0, segments: 2 });
        assert_eq!(swapped.with_segments(3), swapped);
        assert!(harvey_wedge_svg_path(12.0, 12.0, 10.0, 3, 6).contains("A 10.000 10.000"));
        assert!(harvey_wedge_svg_path(12.0, 12.0, 10.0, 0, 4).is_empty());
    }

    #[test]
    fn ooxml_sanitizer_works_safely() {
        assert!(assert_safe_entry_path("../evil.xml").is_err());
        assert!(assert_no_xxe("<!DOCTYPE foo [<!ENTITY x SYSTEM \"file:///etc/passwd\">]>").is_err());

        // Build synthetic pptx zip in memory
        let mut buf = Vec::new();
        {
            let mut w = ZipWriter::new(Cursor::new(&mut buf));
            let opts = SimpleFileOptions::default();
            w.start_file("[Content_Types].xml", opts).unwrap();
            w.write_all(
                br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/ppt/presentation.xml" ContentType="pres"/><Override PartName="/ppt/slides/slide1.xml" ContentType="sld"/><Override PartName="/ppt/comments/comment1.xml" ContentType="cm"/><Override PartName="/ppt/commentAuthors.xml" ContentType="cma"/><Override PartName="/ppt/notesSlides/notesSlide1.xml" ContentType="ns"/></Types>"#,
            ).unwrap();
            w.start_file("_rels/.rels", opts).unwrap();
            w.write_all(br#"<Relationships><Relationship Id="rId1" Type="t" Target="ppt/slides/slide1.xml"/><Relationship Id="rId2" Type="t" Target="docProps/core.xml"/><Relationship Id="rId3" Type="t" Target="ppt/presentation.xml"/></Relationships>"#).unwrap();
            w.start_file("ppt/presentation.xml", opts).unwrap();
            w.write_all(br#"<p:presentation/>"#).unwrap();
            w.start_file("ppt/slides/slide1.xml", opts).unwrap();
            w.write_all(
                br#"<p:sld><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id="1" name="Title 1"/></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="2" name="CC_STICKY_NOTE"/></p:nvSpPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="CC_SLIDE_GUIDE_SAFE"/></p:nvSpPr></p:sp></p:spTree></p:cSld><p:transition spd="med"/><p:timing><p:tnLst/></p:timing></p:sld>"#,
            ).unwrap();
            w.start_file("ppt/comments/comment1.xml", opts).unwrap();
            w.write_all(br#"<p:cmLst><p:cm authorId="0"/></p:cmLst>"#).unwrap();
            w.start_file("ppt/commentAuthors.xml", opts).unwrap();
            w.write_all(br#"<p:cmAuthorLst/>"#).unwrap();
            w.start_file("ppt/notesSlides/notesSlide1.xml", opts).unwrap();
            w.write_all(br#"<p:notes/>"#).unwrap();
            w.start_file("docProps/core.xml", opts).unwrap();
            w.write_all(br#"<cp:coreProperties><dc:creator>Alice Secret</dc:creator><dc:title>Deck</dc:title></cp:coreProperties>"#).unwrap();
            w.start_file("ppt/slides/_rels/slide1.xml.rels", opts).unwrap();
            w.write_all(br#"<Relationships><Relationship Id="rId1" Type="ext" Target="https://example.com" TargetMode="External"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="../comments/comment1.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide1.xml"/></Relationships>"#).unwrap();
            w.finish().unwrap();
        }
        let (clean, report) = sanitize_pptx_bytes(&buf, &SanitizeOptions {
            comments: true,
            notes: true,
            animations: true,
            transitions: true,
            metadata_pii: true,
            stickies: true,
            guides: true,
            data_links: true,
            file_links: false,
            icon_notes: true,
            hidden_slides: true,
            chart_data: true,
        }).unwrap();
        assert_eq!(report.comments_removed, 1);
        assert_eq!(report.notes_removed, 1);
        assert_eq!(report.animations_removed, 1);
        assert_eq!(report.transitions_removed, 1);
        assert_eq!(report.metadata_scrubbed, 1);
        assert_eq!(report.stickies_removed, 1);
        assert_eq!(report.guides_removed, 1);
        assert_eq!(report.data_links_removed, 1);

        let mut check = ZipArchive::new(Cursor::new(clean)).unwrap();
        assert!(check.by_name("ppt/comments/comment1.xml").is_err());
        assert!(check.by_name("ppt/commentAuthors.xml").is_err());
        assert!(check.by_name("ppt/notesSlides/notesSlide1.xml").is_err());
        let mut slide1 = String::new();
        check.by_name("ppt/slides/slide1.xml").unwrap().read_to_string(&mut slide1).unwrap();
        assert!(slide1.contains("Title 1"));
        assert!(!slide1.contains("CC_STICKY_NOTE"));
        assert!(!slide1.contains("CC_SLIDE_GUIDE_SAFE"));
        let mut ct = String::new();
        check.by_name("[Content_Types].xml").unwrap().read_to_string(&mut ct).unwrap();
        assert!(ct.contains("/ppt/presentation.xml"));
        assert!(ct.contains("/ppt/slides/slide1.xml"));
        assert!(!ct.contains("comment1.xml"));
        assert!(!ct.contains("commentAuthors.xml"));
        assert!(!ct.contains("notesSlide1.xml"));
        let mut rels = String::new();
        check.by_name("ppt/slides/_rels/slide1.xml.rels").unwrap().read_to_string(&mut rels).unwrap();
        assert!(!rels.contains("TargetMode=\"External\""));
        assert!(!rels.contains("comment1.xml"));
        assert!(!rels.contains("notesSlide1.xml"));
        let mut core = String::new();
        check.by_name("docProps/core.xml").unwrap().read_to_string(&mut core).unwrap();
        assert!(!core.contains("Alice Secret"));
        assert!(core.contains("Deck"));
    }

    #[test]
    fn ocr_reconstructs_bar_chart_series_and_csv() {
        let boxes = vec![
            OcrTextBox { text: "Q4 Sales".into(), x: 180.0, y: 10.0, width: 120.0, height: 24.0, confidence: 0.99 },
            OcrTextBox { text: "100".into(), x: 10.0, y: 50.0, width: 35.0, height: 18.0, confidence: 0.98 },
            OcrTextBox { text: "0".into(), x: 20.0, y: 250.0, width: 20.0, height: 18.0, confidence: 0.98 },
            OcrTextBox { text: "45".into(), x: 95.0, y: 140.0, width: 30.0, height: 16.0, confidence: 0.97 },
            OcrTextBox { text: "80".into(), x: 205.0, y: 70.0, width: 30.0, height: 16.0, confidence: 0.97 },
            OcrTextBox { text: "US".into(), x: 95.0, y: 270.0, width: 35.0, height: 18.0, confidence: 0.99 },
            OcrTextBox { text: "АРАС".into(), x: 205.0, y: 270.0, width: 35.0, height: 18.0, confidence: 0.99 },
        ];
        let rects = vec![
            DetectedRect { x: 85.0, y: 160.0, width: 50.0, height: 99.0, series_hint: None },
            DetectedRect { x: 195.0, y: 90.0, width: 50.0, height: 169.0, series_hint: None },
        ];
        let chart = reconstruct_chart_from_ocr(&boxes, &rects);
        assert_eq!(chart.chart_type, "column");
        assert_eq!(chart.title, "Q4 Sales");
        assert_eq!(chart.categories, vec!["US", "APAC"]);
        assert_eq!(chart.series[0].values, vec![45.0, 80.0]);
        assert!(chart.csv.contains("US,45"));
    }

    #[test]
    fn ffi_json_entrypoints_round_trip() {
        let call = |f: extern "C" fn(*const std::os::raw::c_char) -> *mut std::os::raw::c_char, json: &str| {
            let input = CString::new(json).unwrap();
            let ptr = f(input.as_ptr());
            assert!(!ptr.is_null());
            let out = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_string();
            cc_free_string(ptr);
            out
        };

        let snap = call(
            cc_snap_guides_json,
            r#"{"moving":{"id":"m","left":38,"top":40,"width":100,"height":50},"others":[],"slide_bounds":{"id":"s","left":0,"top":0,"width":960,"height":540},"threshold_pt":6}"#,
        );
        assert!(snap.contains("slide_margin"));

        let route = call(
            cc_route_connector_json,
            r#"{"source":{"id":"a","left":0,"top":0,"width":100,"height":50},"target":{"id":"b","left":200,"top":0,"width":100,"height":50},"obstacles":[]}"#,
        );
        assert!(route.contains("waypoints"));

        let ind = call(
            cc_indicator_cycle_json,
            r#"{"state":{"kind":"harvey_ball","filled":2,"segments":4},"swap":false}"#,
        );
        assert!(ind.contains("\"tag_value\":\"3/4\""));

        let ocr = call(
            cc_reconstruct_chart_json,
            r#"{"ocr_boxes":[{"text":"Title","x":100,"y":5,"width":60,"height":20}],"rects":[]}"#,
        );
        assert!(ocr.contains("Title"));
    }
}
