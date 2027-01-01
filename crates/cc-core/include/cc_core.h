#ifndef CC_CORE_H
#define CC_CORE_H

#ifdef __cplusplus
extern "C" {
#endif

/** Frees a UTF-8 JSON string returned by any cc_*_json function. */
void cc_free_string(char *ptr);

/** Computes magnetic snap adjustments and visible alignment guides. */
char *cc_snap_guides_json(const char *input_json);

/** Routes a smart edge-to-edge or orthogonal obstacle-avoiding connector. */
char *cc_route_connector_json(const char *input_json);

/** Reconstructs structured chart series + CSV from OCR text boxes and bar rects. */
char *cc_reconstruct_chart_json(const char *input_json);

/** Cycles or swaps Harvey Ball / Checkbox indicator states. */
char *cc_indicator_cycle_json(const char *input_json);

#ifdef __cplusplus
}
#endif

#endif /* CC_CORE_H */
