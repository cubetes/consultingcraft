#ifndef CC_OVERLAY_BRIDGE_H
#define CC_OVERLAY_BRIDGE_H

#include <stdbool.h>
#include <stdint.h>

typedef char *(*cc_poll_scene_json_fn)(void);
typedef int32_t (*cc_apply_shape_op_json_fn)(const char *op_json);
typedef char *(*cc_open_datasheet_json_fn)(uint32_t slide_id, uint32_t shape_id);
typedef char *(*cc_datasheet_action_json_fn)(const char *action_json);
typedef void (*cc_log_message_fn)(const char *msg);
typedef void (*cc_free_string_fn)(char *ptr);
typedef char *(*cc_snap_guides_json_fn)(const char *request_json);
typedef char *(*cc_link_preview_json_fn)(const char *drag_json);
typedef void (*cc_answer_dialog_json_fn)(const char *answer_json);
/* Whether this point of a running show leads to a slide: from the lower left corner of the slide, which is shown this wide. A click goes there. */
typedef bool (*cc_show_link_fn)(double right, double up, double width, bool is_click);

typedef char *(*cc_open_figure_json_fn)(uint32_t slide_id, uint32_t shape_id);
typedef char *(*cc_figure_action_json_fn)(const char *action_json);
/* {"find": "what somebody typed"}, "keys" or "about". A tool runs with the answer "tool". */
typedef char *(*cc_help_json_fn)(const char *question_json);

/* While a pill of the ruler is in the hand: the chart with that scale. Null when the hand has let go. */
typedef char *(*cc_axis_preview_json_fn)(const char *drag_json);
/* The Library: its list, the shapes of its slides, inserting and favorites. */
typedef char* (*cc_library_json_fn)(const char* json);

/// think-cell charts: the list, converting, the originals. NULL: no answer (another deck is in front, or a busy PowerPoint).
typedef char* (*cc_convert_json_fn)(const char* json);

/// The checks and references of the open deck: an action in, how the deck stands after it out. NULL: no answer.
typedef char* (*cc_review_json_fn)(const char* json);

/// Icons from outside: what may go out, and what came back.
typedef char* (*cc_icons_json_fn)(const char* json);

typedef struct CcHostCallbacks {
    cc_poll_scene_json_fn poll_scene_json;
    cc_apply_shape_op_json_fn apply_shape_op_json;
    cc_open_datasheet_json_fn open_datasheet_json;
    cc_datasheet_action_json_fn datasheet_action_json;
    cc_log_message_fn log_message;
    cc_free_string_fn free_string;
    cc_snap_guides_json_fn snap_guides_json;
    cc_link_preview_json_fn link_preview_json;
    cc_answer_dialog_json_fn answer_dialog_json;
    cc_open_figure_json_fn open_figure_json;
    cc_figure_action_json_fn figure_action_json;
    cc_show_link_fn show_link;
    cc_help_json_fn help_json;
    cc_axis_preview_json_fn axis_preview_json;
    cc_library_json_fn library_json;
    cc_convert_json_fn convert_json;
    cc_review_json_fn review_json;
    cc_icons_json_fn icons_json;
} CcHostCallbacks;

#endif /* CC_OVERLAY_BRIDGE_H */
