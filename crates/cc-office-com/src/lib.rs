pub mod coords;
pub mod traits;

pub use coords::{RectPt, RectPx, SlideTransform, DEFAULT_LOGICAL_DPI, POINTS_PER_INCH};
pub use traits::{
    AxisEdit, DatasheetModel, LegendEdit, HostError, MiniToolbarSpec, NativeChartSpec, Needed, OfficeHost,
    OverlayFrame, OverlayGuide, OverlayHandle, OverlayOutline, SelectionKind, SelectionSnapshot,
    ShapeHandle, ShapeOp, ShapeSnapshot, SlideCanvasOverlay, SymbolEdit, TableEdit,
};
