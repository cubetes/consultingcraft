//! 3-way external-edit reconciler comparing stored `model.json` baselines against live shapes.

use crate::persistence::{RectPtBaseline, ShapeBaseline, SlideModel};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const GEOMETRY_TOLERANCE_PT: f64 = 0.5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveShapeState {
    pub cc_shape_id: String,
    pub ppt_shape_id: u32,
    pub name: String,
    pub text: Option<String>,
    pub fill_rgb: Option<u32>,
    pub bounds_pt: RectPtBaseline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExternalEditKind {
    TextChanged {
        baseline: Option<String>,
        live: Option<String>,
    },
    FillChanged {
        baseline: Option<u32>,
        live: Option<u32>,
    },
    PositionMoved {
        baseline: RectPtBaseline,
        live: RectPtBaseline,
        dx_pt: f64,
        dy_pt: f64,
    },
    SizeChanged {
        baseline: RectPtBaseline,
        live: RectPtBaseline,
    },
    ShapeDeleted {
        role: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalEdit {
    pub element_id: String,
    pub cc_shape_id: String,
    pub ppt_shape_id: Option<u32>,
    pub role: String,
    pub kind: ExternalEditKind,
    pub summary: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReconcileReport {
    pub edits: Vec<ExternalEdit>,
    pub deleted_shape_ids: Vec<String>,
}

impl ReconcileReport {
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty() && self.deleted_shape_ids.is_empty()
    }
}

fn norm_text(t: &Option<String>) -> Option<String> {
    // PowerPoint has no text where ours is empty, as under a new column.
    t.as_ref().filter(|s| !s.is_empty()).map(|s| s.replace("\r\n", "\n").replace('\r', "\n"))
}

pub fn reconcile_slide(model: &SlideModel, live_shapes: &[LiveShapeState]) -> ReconcileReport {
    let live_map: BTreeMap<&str, &LiveShapeState> = live_shapes
        .iter()
        .map(|s| (s.cc_shape_id.as_str(), s))
        .collect();

    let mut report = ReconcileReport::default();

    for obj in &model.objects {
        for base in &obj.linked_shapes {
            let Some(live) = live_map.get(base.cc_shape_id.as_str()) else {
                report.deleted_shape_ids.push(base.cc_shape_id.clone());
                report.edits.push(ExternalEdit {
                    element_id: obj.element_id.clone(),
                    cc_shape_id: base.cc_shape_id.clone(),
                    ppt_shape_id: None,
                    role: base.role.clone(),
                    kind: ExternalEditKind::ShapeDeleted {
                        role: base.role.clone(),
                    },
                    summary: format!("Shape '{}' ({}) was deleted outside ConsultingCraft", base.cc_shape_id, base.role),
                });
                continue;
            };

            let bt = norm_text(&base.text);
            let lt = norm_text(&live.text);
            if bt != lt {
                let b_disp = bt.as_deref().unwrap_or("<none>");
                let l_disp = lt.as_deref().unwrap_or("<none>");
                report.edits.push(ExternalEdit {
                    element_id: obj.element_id.clone(),
                    cc_shape_id: base.cc_shape_id.clone(),
                    ppt_shape_id: Some(live.ppt_shape_id),
                    role: base.role.clone(),
                    kind: ExternalEditKind::TextChanged {
                        baseline: base.text.clone(),
                        live: live.text.clone(),
                    },
                    summary: format!("Manual text edit on {}: \"{b_disp}\" -> \"{l_disp}\"", base.role),
                });
            }

            if base.fill_rgb != live.fill_rgb {
                report.edits.push(ExternalEdit {
                    element_id: obj.element_id.clone(),
                    cc_shape_id: base.cc_shape_id.clone(),
                    ppt_shape_id: Some(live.ppt_shape_id),
                    role: base.role.clone(),
                    kind: ExternalEditKind::FillChanged {
                        baseline: base.fill_rgb,
                        live: live.fill_rgb,
                    },
                    summary: format!(
                        "Manual fill edit on {}: {} -> {}",
                        base.role,
                        base.fill_rgb.map(|c| format!("#{c:06X}")).unwrap_or_else(|| "none".into()),
                        live.fill_rgb.map(|c| format!("#{c:06X}")).unwrap_or_else(|| "none".into())
                    ),
                });
            }

            let dx = live.bounds_pt.left - base.bounds_pt.left;
            let dy = live.bounds_pt.top - base.bounds_pt.top;
            if dx.abs() > GEOMETRY_TOLERANCE_PT || dy.abs() > GEOMETRY_TOLERANCE_PT {
                report.edits.push(ExternalEdit {
                    element_id: obj.element_id.clone(),
                    cc_shape_id: base.cc_shape_id.clone(),
                    ppt_shape_id: Some(live.ppt_shape_id),
                    role: base.role.clone(),
                    kind: ExternalEditKind::PositionMoved {
                        baseline: base.bounds_pt,
                        live: live.bounds_pt,
                        dx_pt: dx,
                        dy_pt: dy,
                    },
                    summary: format!(
                        "Manual move on {}: dx={dx:+.1}pt, dy={dy:+.1}pt",
                        base.role
                    ),
                });
            }

            let dw = live.bounds_pt.width - base.bounds_pt.width;
            let dh = live.bounds_pt.height - base.bounds_pt.height;
            if dw.abs() > GEOMETRY_TOLERANCE_PT || dh.abs() > GEOMETRY_TOLERANCE_PT {
                report.edits.push(ExternalEdit {
                    element_id: obj.element_id.clone(),
                    cc_shape_id: base.cc_shape_id.clone(),
                    ppt_shape_id: Some(live.ppt_shape_id),
                    role: base.role.clone(),
                    kind: ExternalEditKind::SizeChanged {
                        baseline: base.bounds_pt,
                        live: live.bounds_pt,
                    },
                    summary: format!(
                        "Manual resize on {}: dw={dw:+.1}pt, dh={dh:+.1}pt",
                        base.role
                    ),
                });
            }
        }
    }

    report
}

pub fn apply_manual_overrides(model: &mut SlideModel, report: &ReconcileReport) {
    for edit in &report.edits {
        for obj in &mut model.objects {
            if obj.element_id != edit.element_id {
                continue;
            }
            let Some(shape) = obj
                .linked_shapes
                .iter_mut()
                .find(|s| s.cc_shape_id == edit.cc_shape_id)
            else {
                continue;
            };
            match &edit.kind {
                ExternalEditKind::TextChanged { live, .. } => {
                    shape.manual_overrides.text_overridden = true;
                    shape.text = live.clone();
                }
                ExternalEditKind::FillChanged { live, .. } => {
                    shape.manual_overrides.fill_overridden = true;
                    shape.fill_rgb = *live;
                }
                ExternalEditKind::PositionMoved { live, .. }
                | ExternalEditKind::SizeChanged { live, .. } => {
                    shape.manual_overrides.position_overridden = true;
                    shape.bounds_pt = *live;
                }
                ExternalEditKind::ShapeDeleted { .. } => {}
            }
        }
    }
}

pub fn deleted_shape_recovery_specs(
    model: &SlideModel,
    report: &ReconcileReport,
) -> Vec<ShapeBaseline> {
    let mut out = Vec::new();
    for obj in &model.objects {
        for shape in &obj.linked_shapes {
            if report.deleted_shape_ids.contains(&shape.cc_shape_id) {
                out.push(shape.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::{ManualOverrides, TrackedObject, FORMAT_VERSION};

    fn test_model() -> SlideModel {
        SlideModel {
            format_version: FORMAT_VERSION,
            container_id: "el_1".into(),
            objects: vec![TrackedObject {
                element_id: "el_1".into(),
                kind: "data_container".into(),
                title: "Test".into(),
                sheet_name: None,
                chart_config: None,
                shape_ids: Vec::new(),
                linked_shapes: vec![
                    ShapeBaseline {
                        cc_shape_id: "cc_card".into(),
                        role: "container_card".into(),
                        text: Some("Original Card".into()),
                        fill_rgb: Some(0x1B365D),
                        bounds_pt: RectPtBaseline {
                            left: 100.0,
                            top: 100.0,
                            width: 300.0,
                            height: 180.0,
                        },
                        manual_overrides: ManualOverrides::default(),
                    },
                    ShapeBaseline {
                        cc_shape_id: "cc_label".into(),
                        role: "summary_label".into(),
                        text: Some("Total: 100".into()),
                        fill_rgb: Some(0xEEF2F6),
                        bounds_pt: RectPtBaseline {
                            left: 100.0,
                            top: 292.0,
                            width: 300.0,
                            height: 40.0,
                        },
                        manual_overrides: ManualOverrides::default(),
                    },
                ],
            }],
        }
    }

    #[test]
    fn an_empty_text_is_the_same_as_none_but_a_deleted_one_is_an_edit() {
        let mut model = test_model();
        let live = |model: &SlideModel| -> Vec<LiveShapeState> {
            let shape = |b: &ShapeBaseline| LiveShapeState { cc_shape_id: b.cc_shape_id.clone(), ppt_shape_id: 2, name: String::new(), text: None, fill_rgb: b.fill_rgb, bounds_pt: b.bounds_pt };
            model.objects[0].linked_shapes.iter().map(shape).collect()
        };
        assert_eq!(reconcile_slide(&model, &live(&model)).edits.len(), 2);
        for shape in &mut model.objects[0].linked_shapes {
            shape.text = Some(String::new());
        }
        assert_eq!(reconcile_slide(&model, &live(&model)).edits, []);
    }

    #[test]
    fn reconciler_detects_text_fill_move_and_preserves_overrides() {
        let mut model = test_model();
        let live = vec![
            LiveShapeState {
                cc_shape_id: "cc_card".into(),
                ppt_shape_id: 2,
                name: "CC_Container_Card".into(),
                text: Some("Original Card".into()),
                fill_rgb: Some(0x00A896),
                bounds_pt: RectPtBaseline {
                    left: 145.0,
                    top: 120.0,
                    width: 300.0,
                    height: 180.0,
                },
            },
            LiveShapeState {
                cc_shape_id: "cc_label".into(),
                ppt_shape_id: 3,
                name: "CC_Summary_Label".into(),
                text: Some("Manual Override Text".into()),
                fill_rgb: Some(0xEEF2F6),
                bounds_pt: RectPtBaseline {
                    left: 100.0,
                    top: 292.0,
                    width: 300.0,
                    height: 40.0,
                },
            },
        ];

        let report = reconcile_slide(&model, &live);
        assert_eq!(report.edits.len(), 3);
        assert!(report.edits.iter().any(|e| matches!(e.kind, ExternalEditKind::FillChanged { .. })));
        assert!(report.edits.iter().any(|e| matches!(e.kind, ExternalEditKind::PositionMoved { .. })));
        assert!(report.edits.iter().any(|e| matches!(e.kind, ExternalEditKind::TextChanged { .. })));

        apply_manual_overrides(&mut model, &report);
        let card = &model.objects[0].linked_shapes[0];
        let label = &model.objects[0].linked_shapes[1];
        assert!(card.manual_overrides.fill_overridden);
        assert!(card.manual_overrides.position_overridden);
        assert!(label.manual_overrides.text_overridden);
        assert_eq!(label.text.as_deref(), Some("Manual Override Text"));

        // Re-reconciling after persisting overrides produces zero edits.
        assert!(reconcile_slide(&model, &live).is_empty());
    }

    #[test]
    fn reconciler_recovers_deleted_shape_spec() {
        let model = test_model();
        let live = vec![LiveShapeState {
            cc_shape_id: "cc_card".into(),
            ppt_shape_id: 2,
            name: "CC_Container_Card".into(),
            text: Some("Original Card".into()),
            fill_rgb: Some(0x1B365D),
            bounds_pt: RectPtBaseline {
                left: 100.0,
                top: 100.0,
                width: 300.0,
                height: 180.0,
            },
        }];

        let report = reconcile_slide(&model, &live);
        assert_eq!(report.deleted_shape_ids, vec!["cc_label"]);
        let specs = deleted_shape_recovery_specs(&model, &report);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].role, "summary_label");
        assert_eq!(specs[0].text.as_deref(), Some("Total: 100"));
    }
}
