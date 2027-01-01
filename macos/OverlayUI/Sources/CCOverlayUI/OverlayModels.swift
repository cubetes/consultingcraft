import AppKit
import Foundation

struct RectPt: Codable, Equatable {
    let left: Double
    let top: Double
    let width: Double
    let height: Double

    func contains(x: Double, y: Double) -> Bool {
        x >= left && x <= left + width && y >= top && y <= top + height
    }
}

struct RectPx: Codable, Equatable {
    let x: Double
    let y: Double
    let width: Double
    let height: Double
}

struct SlideTransform: Codable, Equatable {
    let slideOriginScreenPx: [Double]
    let scalePxPerPt: Double
    let slideSizePt: [Double]
    let dpiScale: Double
    let activeSlideId: UInt32

    enum CodingKeys: String, CodingKey {
        case slideOriginScreenPx = "slide_origin_screen_px"
        case scalePxPerPt = "scale_px_per_pt"
        case slideSizePt = "slide_size_pt"
        case dpiScale = "dpi_scale"
        case activeSlideId = "active_slide_id"
    }

    var originX: Double { slideOriginScreenPx.count > 0 ? slideOriginScreenPx[0] : 0 }
    var originY: Double { slideOriginScreenPx.count > 1 ? slideOriginScreenPx[1] : 0 }
    var slideW: Double { slideSizePt.count > 0 ? slideSizePt[0] : 960 }
    var slideH: Double { slideSizePt.count > 1 ? slideSizePt[1] : 540 }

    func slideRectToScreenPx(_ rect: RectPt) -> RectPx {
        RectPx(
            x: originX + rect.left * scalePxPerPt,
            y: originY + rect.top * scalePxPerPt,
            width: rect.width * scalePxPerPt,
            height: rect.height * scalePxPerPt
        )
    }

    func screenPxToSlidePt(x: Double, y: Double) -> CGPoint {
        guard scalePxPerPt > 0 else { return .zero }
        return CGPoint(
            x: (x - originX) / scalePxPerPt,
            y: (y - originY) / scalePxPerPt
        )
    }

    func screenPxToCocoaRect(_ rectPx: RectPx, primaryScreenHeightPt: CGFloat) -> NSRect {
        let dpi = max(dpiScale, 1.0)
        let xPt = rectPx.x / dpi
        let yTopPt = rectPx.y / dpi
        let wPt = rectPx.width / dpi
        let hPt = rectPx.height / dpi
        let yBottomPt = primaryScreenHeightPt - (yTopPt + hPt)
        return NSRect(x: xPt, y: yBottomPt, width: wPt, height: hPt)
    }

    func cocoaPointToScreenPx(_ pt: NSPoint, primaryScreenHeightPt: CGFloat) -> (Double, Double) {
        let dpi = max(dpiScale, 1.0)
        let xPx = Double(pt.x) * dpi
        let yTopPt = Double(primaryScreenHeightPt - pt.y)
        return (xPx, yTopPt * dpi)
    }

    func slideBoundsScreenPx() -> RectPx {
        slideRectToScreenPx(RectPt(left: 0, top: 0, width: slideW, height: slideH))
    }
}

struct ShapeSnapshot: Codable, Equatable {
    let shapeId: UInt32
    let name: String
    let boundsPt: RectPt
    let zOrder: Int32
    let fillRgb: UInt32?
    let lineRgb: UInt32?
    let lineWeightPt: Double?
    let lineDashStyle: Int32?
    let fontName: String?
    let fontSizePt: Double?
    let hasText: Bool
    let text: String?
    let tags: [[String]]?

    enum CodingKeys: String, CodingKey {
        case shapeId = "shape_id"
        case name
        case boundsPt = "bounds_pt"
        case zOrder = "z_order"
        case fillRgb = "fill_rgb"
        case lineRgb = "line_rgb"
        case lineWeightPt = "line_weight_pt"
        case lineDashStyle = "line_dash_style"
        case fontName = "font_name"
        case fontSizePt = "font_size_pt"
        case hasText = "has_text"
        case text
        case tags
    }

    func tagValue(_ key: String) -> String? {
        guard let tags else { return nil }
        for pair in tags where pair.count >= 2 && pair[0] == key {
            return pair[1]
        }
        return nil
    }

    /// A label of a chart is no title, but a title can be cited, or be one that we made.
    var canBeTitle: Bool {
        (tags ?? []).allSatisfy { $0.first == "CC_CITE" || $0.first == "CC_PART" && $0.last?.contains(#""part":"title""#) == true }
    }

    /// Set on the boxes of a grid, not on the symbols that sit in them.
    var gridBox: GridCell? {
        // The tag comes from the deck, and a deck can come from anybody.
        guard let json = tagValue("CC_CELL")?.data(using: .utf8),
              let cell = try? JSONDecoder().decode(GridCell.self, from: json), cell.slot == nil,
              cell.place.count == 2, cell.place.allSatisfy((0..<10000).contains) else { return nil }
        return cell
    }

    /// Inside a box, which moves it along.
    var isInBox: Bool {
        tagValue("CC_CELL") != nil && gridBox == nil
    }

    /// Boxes of a grid and symbols are dragged by the canvas, so that they can snap.
    var snapsWhenDragged: Bool {
        tagValue("CC_CELL") != nil || tagValue("CC_INDICATOR") != nil
    }

    /// A connector that goes around the boxes. Its frame may cover them.
    var isLink: Bool {
        tagValue("CC_LINK") != nil
    }

    var isConsultingCraftContainer: Bool {
        tagValue("CC_SHAPE_ID") != nil || tagValue("CC_ELEMENT_ID") != nil
    }

    /// The ground of a chart, as large as all of it.
    var isChartFrame: Bool {
        tagValue("CC_ELEMENT_ID").map { tagValue("CC_SHAPE_ID") == "\($0)_frame" } ?? false
    }
}

/// Where a box stands in the grid it belongs to.
struct GridCell: Decodable {
    let grid: String
    let kind: String
    /// Column and row.
    let place: [Int]
    let slot: Int?

    /// Where the next box can go.
    var nextSides: [Side] {
        switch kind {
        case "boxes", "table": return [.right, .below]
        case "flow": return [.right]
        default: return []
        }
    }
}

/// A side of a box.
enum Side {
    case right, below
}

struct SelectionSnapshot: Codable, Equatable {
    let activeSlideId: UInt32
    let activeSlideIndex: UInt32
    let zoomPercent: Double
    let selectionKind: String
    let selectedShapeIds: [UInt32]
    let shapes: [ShapeSnapshot]

    enum CodingKeys: String, CodingKey {
        case activeSlideId = "active_slide_id"
        case activeSlideIndex = "active_slide_index"
        case zoomPercent = "zoom_percent"
        case selectionKind = "selection_kind"
        case selectedShapeIds = "selected_shape_ids"
        case shapes
    }
}

struct MiniToolbarSpec: Codable, Equatable {
    let shapeIds: [UInt32]
    let canFill: Bool
    let fillRgb: UInt32?
    let lineRgb: UInt32?
    let lineWeightPt: Double?
    let lineDashStyle: Int32?
    let fontName: String?
    let fontSizePt: Double?

    enum CodingKeys: String, CodingKey {
        case shapeIds = "shape_ids"
        case canFill = "can_fill"
        case fillRgb = "fill_rgb"
        case lineRgb = "line_rgb"
        case lineWeightPt = "line_weight_pt"
        case lineDashStyle = "line_dash_style"
        case fontName = "font_name"
        case fontSizePt = "font_size_pt"
    }
}

struct ExternalEditSummary: Codable, Equatable {
    let elementId: String
    let ccShapeId: String
    let role: String
    let summary: String

    enum CodingKeys: String, CodingKey {
        case elementId = "element_id"
        case ccShapeId = "cc_shape_id"
        case role
        case summary
    }
}

struct DatasheetGridSnapshot: Codable, Equatable {
    let title: String
    let rows: Int
    let cols: Int
    let colHeaders: [String]
    let rawGrid: [[String]]
    let displayGrid: [[String]]
    let canUndo: Bool
    let canRedo: Bool

    enum CodingKeys: String, CodingKey {
        case title
        case rows
        case cols
        case colHeaders = "col_headers"
        case rawGrid = "raw_grid"
        case displayGrid = "display_grid"
        case canUndo = "can_undo"
        case canRedo = "can_redo"
    }
}

struct DatasheetStatePayload: Codable {
    let ok: Bool
    let slideId: UInt32
    let shapeId: UInt32
    let committed: Bool
    let grid: DatasheetGridSnapshot
    let externalEdits: [ExternalEditSummary]
    let error: String?
    let title: String
    let slideNumber: Int?
    /// The color of each row in the chart.
    let rowRgb: [UInt32?]?
    let parts: [SheetPart]?
    /// Still the numbers every new chart starts with.
    let isExample: Bool?
    /// What the last change did: "EU5 FY27E: 240 → 255".
    let last: String?
    /// "From Sales 2026.xlsx, Data!A1:E6"
    let link: String?
    /// Row and column of the cell that `error` is about.
    let problem: [Int]?
    /// The order of the rows or of the columns has a meaning, as the columns of a plan have.
    let fixedRows: Bool?
    let fixedCols: Bool?
    /// Cells whose names the converting has guessed, as row and column from 0, and other charts that still have such cells.
    let guessed: [[Int]]?
    let moreGuessed: Int?
    /// Only for a map.
    let map: MapNames?

    enum CodingKeys: String, CodingKey {
        case ok
        case slideId = "slide_id"
        case shapeId = "shape_id"
        case committed
        case grid
        case externalEdits = "external_edits"
        case error
        case title
        case slideNumber = "slide_number"
        case rowRgb = "row_rgb"
        case parts
        case isExample = "is_example"
        case last
        case link
        case problem
        case fixedRows = "fixed_rows"
        case fixedCols = "fixed_cols"
        case guessed
        case moreGuessed = "more_guessed"
        case map
    }
}

/// The names of a map: those of the sheet that are not on it, and all to choose from.
struct MapNames: Codable, Equatable {
    struct Unknown: Codable, Equatable {
        let row: Int
        let typed: String
        /// The one that is probably meant.
        let meant: String?
    }

    /// "countries" or "regions"
    let of: String
    let unknown: [Unknown]
    /// What else of the sheet the map does not show.
    let note: String?
    /// The first one of each is shown and written.
    let names: [[String]]
}

/// A shape of the chart and its cell. Without a column it stands for the whole row.
struct SheetPart: Codable, Equatable {
    let shapeId: UInt32
    let row: Int
    let col: Int?
    let arc: Arc?

    enum CodingKeys: String, CodingKey {
        case shapeId = "shape_id"
        case row
        case col
        case arc
    }

    /// Of a slice: from where to where, clockwise from three o'clock, and how much of its radius is empty.
    struct Arc: Codable, Equatable {
        let startDeg: Double
        let endDeg: Double
        let hole: Double

        enum CodingKeys: String, CodingKey {
            case startDeg = "start_deg"
            case endDeg = "end_deg"
            case hole
        }
    }
}

/// The whole state of the panel of a diagram, as the host answers to every action.
struct FigureStatePayload: Decodable {
    let ok: Bool
    /// Which diagram this is, in words.
    let heading: String
    let slideId: UInt32
    let shapeId: UInt32
    let columns: [String]
    /// The highest level a row can have. 0 is a diagram without groups.
    let levels: Int
    let rows: [FigureRow]
    /// The row to select. Nothing keeps the selection.
    let selected: Int?
    let choices: [FigureChoice]
    /// All icons to choose from, when the parts can carry one.
    let icons: [FigureIcon]?
    let canUndo: Bool
    let notice: String?
    let error: String?
    /// Its kind alone, such as “Wheel”.
    let name: String?
    /// It has just been inserted. Only the first state says so.
    let isNew: Bool?

    enum CodingKeys: String, CodingKey {
        case ok, heading, columns, levels, rows, selected, choices, icons, notice, error, name
        case slideId = "slide_id"
        case shapeId = "shape_id"
        case canUndo = "can_undo"
        case isNew = "is_new"
    }
}

struct FigureRow: Decodable, Equatable {
    /// 0 for a part, higher for the heading of a group.
    let level: Int
    let rgb: UInt32?
    var icon: String?
    let cells: [String]
    /// The shape that gives the row its color, in points of the slide. Its steps are those of an icon.
    var outline: [[Double]]?
    /// x, y, width and height of the words that do not stand on that shape.
    var texts: [[Double]]?
}

struct FigureIcon: Decodable, Equatable {
    let id: String
    let name: String
    /// Other words that find it in the search.
    let words: String?
    /// One closed, filled path: two handles and the end of each step, the first one being the start. From -1 to 1, y pointing down.
    let steps: [[Double]]
}

/// Something to choose. `control` says which of the other values it has.
struct FigureChoice: Decodable, Equatable {
    let id: String
    let label: String
    let control: String
    var options: [String]?
    /// The options of "colors".
    var colors: [Color]?
    var least: Int?
    var most: Int?
    var step: Int?
    var unit: String?
    /// The `value` of a pick, a menu or a slider.
    var number = 0
    /// The `value` of a field.
    var words = ""
    /// Where it stands in the column.
    var place: Place?
    /// For each option of a look the figure as it would be, in a box of 960 x 540. Only while the column asks for them.
    var pictures: [[Shape]]?

    enum Place: String, Decodable { case looks, below, icons, more }

    /// One closed path, whose steps are those of an icon.
    struct Shape: Decodable, Equatable {
        let rgb: UInt32
        let steps: [[Double]]
    }

    struct Color: Decodable, Equatable {
        let name: String
        /// Nothing for "Automatic".
        let rgb: UInt32?
    }

    enum CodingKeys: String, CodingKey {
        case id, label, control, options, least, most, step, unit, value, place, pictures
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        label = try c.decode(String.self, forKey: .label)
        control = try c.decode(String.self, forKey: .control)
        if control == "colors" {
            colors = try c.decode([Color].self, forKey: .options)
        } else {
            options = try c.decodeIfPresent([String].self, forKey: .options)
        }
        least = try c.decodeIfPresent(Int.self, forKey: .least)
        most = try c.decodeIfPresent(Int.self, forKey: .most)
        step = try c.decodeIfPresent(Int.self, forKey: .step)
        unit = try c.decodeIfPresent(String.self, forKey: .unit)
        if control == "words" {
            words = try c.decode(String.self, forKey: .value)
        } else {
            number = try c.decode(Int.self, forKey: .value)
        }
        // A place of a later version is no reason to show no column at all.
        place = try c.decodeIfPresent(String.self, forKey: .place).flatMap(Place.init)
        pictures = try c.decodeIfPresent([[Shape]].self, forKey: .pictures)
    }
}

struct ChartLabelAnchor: Codable, Equatable {
    let ccShapeId: String
    let pptShapeId: UInt32
    let role: String
    let seriesIdx: Int?
    let anchorXPt: Double
    let anchorYPt: Double
    let offsetDxPt: Double
    let offsetDyPt: Double
    let boundsPt: RectPt

    enum CodingKeys: String, CodingKey {
        case ccShapeId = "cc_shape_id"
        case pptShapeId = "ppt_shape_id"
        case role
        case seriesIdx = "series_idx"
        case anchorXPt = "anchor_x_pt"
        case anchorYPt = "anchor_y_pt"
        case offsetDxPt = "offset_dx_pt"
        case offsetDyPt = "offset_dy_pt"
        case boundsPt = "bounds_pt"
    }
}

struct ChartDecorationPayload: Codable, Equatable {
    let id: Int
    let kind: String
    let unit: String?
    let style: String?
    let styles: [String]
}

struct ChartHandlePayload: Codable, Equatable {
    let decoId: Int
    let handle: String
    let boundsPt: RectPt
    let dotXPt: Double
    let dotYPt: Double

    var dot: CGPoint { CGPoint(x: dotXPt, y: dotYPt) }

    enum CodingKeys: String, CodingKey {
        case decoId = "deco_id"
        case handle
        case boundsPt = "bounds_pt"
        case dotXPt = "dot_x_pt"
        case dotYPt = "dot_y_pt"
    }
}

struct MekkoPayload: Codable, Equatable {
    let absolute: Bool?
    let otherPct: Int

    enum CodingKeys: String, CodingKey {
        case absolute
        case otherPct = "other_pct"
    }
}

/// A popup for a setting that only this kind of chart has.
struct ChartOptionPayload: Codable, Equatable {
    let id: String
    let tip: String
    let choices: [String]
    let selected: Int
}

struct ChartContextPayload: Codable, Equatable {
    let elementId: String
    let kind: String
    let title: String
    let boundsPt: RectPt
    let numberFormat: String
    let decimals: UInt8
    let labelContent: String
    let gapWidthPct: UInt16?
    let fontName: String
    let isFlippable: Bool
    let selectedLabelShapeId: String?
    let selectedSeriesIdx: Int?
    let selectedSeriesFillRgb: UInt32?
    let seriesColors: [UInt32]
    let labelAnchors: [ChartLabelAnchor]
    let decoration: ChartDecorationPayload?
    let handles: [ChartHandlePayload]
    let canAdd: [String]
    let upsideDown: Bool?
    let mekko: MekkoPayload?
    let options: [ChartOptionPayload]
    /// Of a map: how each choice of "map_view" looks.
    var mapFaces: [[MapPart]]?
    let hasNumbers: Bool
    let canReorder: Bool
    /// The number of the selected part, when a hand can change it.
    var pull: ValuePull?
    var trace: ChartTrace?
    /// The selected item of a plan.
    var plan: PlanItem?
    /// The selected axis, and the selected legend.
    var axis: ChartAxis?
    var legend: ChartLegend?

    enum CodingKeys: String, CodingKey {
        case pull, trace, plan, axis, legend
        case elementId = "element_id"
        case kind
        case title
        case boundsPt = "bounds_pt"
        case numberFormat = "number_format"
        case decimals
        case labelContent = "label_content"
        case gapWidthPct = "gap_width_pct"
        case fontName = "font_name"
        case isFlippable = "is_flippable"
        case selectedLabelShapeId = "selected_label_shape_id"
        case selectedSeriesIdx = "selected_series_idx"
        case selectedSeriesFillRgb = "selected_series_fill_rgb"
        case seriesColors = "series_colors"
        case labelAnchors = "label_anchors"
        case decoration
        case handles
        case canAdd = "can_add"
        case upsideDown = "upside_down"
        case mekko
        case options
        case mapFaces = "map_faces"
        case hasNumbers = "has_numbers"
        case canReorder = "can_reorder"
    }
}

struct ScenePayload: Decodable {
    let ok: Bool
    var transform: SlideTransform
    let selection: SelectionSnapshot
    let isSlideActive: Bool
    let isInNotes: Bool?
    let miniToolbar: MiniToolbarSpec?
    let chartContext: ChartContextPayload?
    let symbols: SymbolContext?
    let textBoxTool: Bool
    let squeezedGrids: [RectPt]
    /// The shapes that connectors are attached to.
    let linkedShapeIds: [UInt32]
    let sourceBadges: [SourceBadge]
    /// The frames of the charts that still have their example numbers.
    let exampleShapeIds: [UInt32]
    let agenda: AgendaList?
    let sheetChanged: Bool
    /// The open diagram changed on the slide without its panel.
    let figureChanged: Bool?
    let windowFramePx: RectPx?
    let externalEdits: [ExternalEditSummary]?
    let waiting: WaitingFor?
    let slidePictures: SlidePictures?
    let step: Step?
    let deckColors: [DeckColor]?
    /// What the slide is painted with. Nil on a photo.
    let groundRgb: UInt32?
    let tint: PickedTint?
    /// One line under the strip of tints.
    let note: String?
    /// The think-cell charts of the deck.
    let convert: ConvertScene?
    /// False as soon as our last step cannot be taken back any more.
    let canTakeBack: Bool?

    enum CodingKeys: String, CodingKey {
        case ok
        case transform
        case selection
        case isSlideActive = "is_slide_active"
        case isInNotes = "is_in_notes"
        case miniToolbar = "mini_toolbar"
        case chartContext = "chart_context"
        case symbols
        case textBoxTool = "text_box_tool"
        case squeezedGrids = "squeezed_grids"
        case linkedShapeIds = "linked_shape_ids"
        case sourceBadges = "source_badges"
        case exampleShapeIds = "example_shape_ids"
        case agenda
        case sheetChanged = "sheet_changed"
        case figureChanged = "figure_changed"
        case windowFramePx = "window_frame_px"
        case externalEdits = "external_edits"
        case waiting
        case slidePictures = "slide_pictures"
        case step
        case deckColors = "deck_colors"
        case groundRgb = "ground_rgb"
        case tint
        case note
        case convert
        case canTakeBack = "can_take_back"
    }

    /// The whole of what a tool waits for, when this shape belongs to it. Nothing for one that will not do.
    func awaited(at shape: ShapeSnapshot) -> [ShapeSnapshot] {
        if let chart = shape.tagValue("CC_ELEMENT_ID") { return selection.shapes.filter { $0.tagValue("CC_ELEMENT_ID") == chart } }
        return waiting?.what == "chart_or_diagram" && shape.tagValue("CC_FIGURE") != nil ? [shape] : []
    }
}

/// All that the host says while the tools on the slide are off.
struct OffPayload: Decodable {
    let step: Step?
}

/// One of the up to eight colors of the deck, with what its tints look like on this slide: 100, 80, 60, 40 and 20 %.
struct DeckColor: Decodable, Equatable {
    let slot: UInt8
    let rgb: UInt32
    let name: String
    let steps: [UInt32]
}

/// The color of the selection. Nil in the scene stands for a color that is none of the deck.
enum PickedTint: Decodable, Equatable {
    /// Without a percent when several shapes have this color in different tints.
    case one(slot: UInt8, pct: UInt8?)
    case different

    private enum CodingKeys: String, CodingKey { case slot, pct }

    init(from decoder: Decoder) throws {
        guard let one = try? decoder.container(keyedBy: CodingKeys.self) else {
            self = .different
            return
        }
        self = .one(slot: try one.decode(UInt8.self, forKey: .slot), pct: try one.decodeIfPresent(UInt8.self, forKey: .pct))
    }
}

/// A tool goes on after a click on this: "chart" or "chart_or_diagram".
struct WaitingFor: Codable {
    let what, say: String
}

/// The first slides that the open question would send, and how many more there are. They come once, a moment after it.
struct SlidePictures: Codable {
    struct Slide: Codable { let number: Int, png: String }

    let slides: [Slide]
    let more: Int
}

/// The list on the agenda slide. Its gaps are counted from 0, before the first line, to the number of lines.
struct AgendaList: Codable, Equatable {
    struct Line: Codable, Equatable {
        /// 0 for a section, 1 for a sub-section.
        let level: Int
        let boundsPt: RectPt
        /// How high its first row is; a long name has more than one.
        let rowPt: Double

        enum CodingKeys: String, CodingKey {
            case level, boundsPt = "bounds_pt", rowPt = "row_pt"
        }
    }

    let shapeId: UInt32
    let lines: [Line]

    enum CodingKeys: String, CodingKey {
        case shapeId = "shape_id", lines
    }

    /// Sub-sections with no section above them count as sections.
    private func isSection(_ line: Int) -> Bool {
        guard lines.indices.contains(line) else { return true }
        return lines[line].level == 0 || !lines[..<line].contains { $0.level == 0 }
    }

    /// The lines that move together: a section takes its sub-sections along.
    func block(of line: Int) -> Range<Int> {
        guard lines.indices.contains(line) else { return 0..<0 }
        return line..<(isSection(line) ? (line + 1...lines.count).first(where: isSection) ?? lines.count : line + 1)
    }

    /// Where a line lands that is dropped in this gap. A section goes to the nearer end of another one with its
    /// sub-sections, and in the middle on the way it was dragged. `cc_core::agenda::drop_line` has the same rule.
    func landing(of line: Int, in gap: Int) -> Int {
        guard lines.indices.contains(line), (0...lines.count).contains(gap), isSection(line), !isSection(gap) else { return gap }
        let (start, end) = ((0..<gap).last(where: isSection) ?? 0, (gap...lines.count).first(where: isSection) ?? lines.count)
        let (above, below) = (gap - start, end - gap)
        return above < below || (above == below && line > gap) ? start : end
    }

    func gap(at y: Double) -> Int {
        (0...lines.count).min { abs(height(ofGap: $0) - y) < abs(height(ofGap: $1) - y) } ?? 0
    }

    /// The middle between two lines.
    func height(ofGap gap: Int) -> Double {
        guard !lines.isEmpty else { return 0 }
        let above = gap > 0 && gap - 1 < lines.count ? lines[gap - 1].boundsPt : nil
        let below = gap >= 0 && gap < lines.count ? lines[gap].boundsPt : nil
        let edges = [above.map { $0.top + $0.height }, below?.top].compactMap { $0 }
        return edges.isEmpty ? 0 : edges.reduce(0, +) / Double(edges.count)
    }

    func isMoved(_ line: Int, to gap: Int) -> Bool {
        let block = block(of: line)
        return gap < block.lowerBound || gap > block.upperBound
    }
}

/// A line of the agenda on the screen, and the grip beside its first row. Grips keep their size at every zoom.
struct GripLine {
    let text: NSRect
    let grip: NSRect

    init(text: NSRect, row: NSRect) {
        self.text = text
        let size = NSSize(width: Look.gripSize.width, height: min(Look.gripSize.height, row.height))
        grip = NSRect(origin: NSPoint(x: text.minX - Look.gripDistance - size.width, y: row.midY - size.height / 2), size: size)
    }
}

/// The line of the agenda under the pointer.
struct GripSpot: Equatable {
    let line: Int
    let isOnGrip: Bool

    init(line: Int, isOnGrip: Bool) { (self.line, self.isOnGrip) = (line, isOnGrip) }

    /// Nil when the pointer is not near the list.
    init?(at pointer: NSPoint, in lines: [GripLine]) {
        let list = lines.reduce(NSRect.null) { $0.union($1.text).union($1.grip) }
        func distance(_ line: GripLine) -> CGFloat { max(line.text.minY - pointer.y, pointer.y - line.text.maxY, 0) }
        guard list.insetBy(dx: -Look.gripReach, dy: -Look.gripReach).contains(pointer),
              let line = lines.indices.min(by: { distance(lines[$0]) < distance(lines[$1]) }) else { return nil }
        self.init(line: line, isOnGrip: lines[line].grip.insetBy(dx: -Look.tight, dy: -Look.tight).contains(pointer))
    }
}

/// Beside a chart that needs a look. One without an element is only to read.
struct SourceBadge: Codable {
    let shapeId: UInt32
    let elementId: String
    let text: String
    /// "105 → 118" or "3 numbers changed"
    var detail: String?

    enum CodingKeys: String, CodingKey {
        case shapeId = "shape_id", elementId = "element_id", text, detail
    }
}

/// The symbols of the selection; nil in the scene when it could not hold any.
struct SymbolContext: Codable {
    /// Filled parts and all parts.
    let ball: [Int]?
    let checkbox: String?
    /// Whether a cell of a table is selected.
    let table: Bool
}

struct SnapRect: Encodable {
    let id: String
    let left: Double
    let top: Double
    let width: Double
    let height: Double

    init(id: String, _ r: RectPt) {
        (self.id, left, top, width, height) = (id, r.left, r.top, r.width, r.height)
    }
}

struct SnapRequest: Encodable {
    let moving: SnapRect
    let others: [SnapRect]
    let slide_bounds: SnapRect
    let threshold_pt: Double
}

struct SnapResult: Decodable {
    struct Guide: Decodable {
        let orientation: String
        let position: Double
        let start: Double
        let end: Double
    }

    let dx: Double
    let dy: Double
    let guides: [Guide]
}

struct LinkPoint: Decodable {
    let x: Double
    let y: Double
}

/// Nil for a pattern, which has none.
func rgb(of color: NSColor) -> UInt32? {
    guard let color = color.usingColorSpace(.sRGB) else { return nil }
    let parts: [CGFloat] = [color.redComponent, color.greenComponent, color.blueComponent]
    return parts.reduce(0) { $0 << 8 | UInt32(($1 * 255).rounded()) }
}

func colorFromRGB(_ rgb: UInt32, alpha: CGFloat = 1.0) -> NSColor {
    let r = CGFloat((rgb >> 16) & 0xFF) / 255.0
    let g = CGFloat((rgb >> 8) & 0xFF) / 255.0
    let b = CGFloat(rgb & 0xFF) / 255.0
    return NSColor(srgbRed: r, green: g, blue: b, alpha: alpha)
}

func primaryScreenHeightPt() -> CGFloat {
    NSScreen.screens.first?.frame.height ?? 900.0
}

extension String {
    /// With quotes, for a message to the host: names out of a deck may hold quotes themselves.
    var asJson: String {
        (try? JSONEncoder().encode(self)).map { String(decoding: $0, as: UTF8.self) } ?? "\"\""
    }
}
