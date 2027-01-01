/// What the toolbar before M18 sent, recorded from it on 2026-12-24 before it was deleted. After each @ stand the charts or boxes, and
/// what has to be selected in the chart. Without the fills: they were eight fixed colors, and now they are those of the deck.
let sentBefore = #"""
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute | no series
{"op":"add_decoration","element_id":"demo","kind":"axis_break","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"bracket","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"difference","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"series_bracket","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"series_difference","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"value_line","series_idx":null}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, next_year | no series
{"op":"add_decoration","element_id":"demo","kind":"cagr","series_idx":null}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut, scatter, bubble, next_year | always
{"op":"update_chart_style","element_id":"demo","decimals":0}
{"op":"update_chart_style","element_id":"demo","decimals":1}
{"op":"update_chart_style","element_id":"demo","decimals":2}
{"op":"update_chart_style","element_id":"demo","decimals":3}
{"op":"update_chart_style","element_id":"demo","number_format":"currency","label_content":"value"}
{"op":"update_chart_style","element_id":"demo","number_format":"number","label_content":"both"}
{"op":"update_chart_style","element_id":"demo","number_format":"number","label_content":"none"}
{"op":"update_chart_style","element_id":"demo","number_format":"number","label_content":"percent"}
{"op":"update_chart_style","element_id":"demo","number_format":"number","label_content":"series_name"}
{"op":"update_chart_style","element_id":"demo","number_format":"number","label_content":"value"}
{"op":"update_chart_style","element_id":"demo","number_format":"percent","label_content":"value"}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, waterfall, waterfall_bar | always
{"op":"update_chart_style","element_id":"demo","flip":true}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut, scatter, bubble, gantt, forest_plot, kaplan_meier, next_year | always
{"op":"update_chart_style","element_id":"demo","font_name":"Aptos"}
{"op":"update_chart_style","element_id":"demo","font_name":"Arial"}
{"op":"update_chart_style","element_id":"demo","font_name":"Calibri"}
{"op":"update_chart_style","element_id":"demo","font_name":"Georgia"}
{"op":"update_chart_style","element_id":"demo","font_name":"Helvetica Neue"}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, combo, waterfall, waterfall_bar | always
{"op":"update_chart_style","element_id":"demo","gap_width_pct":100}
{"op":"update_chart_style","element_id":"demo","gap_width_pct":150}
{"op":"update_chart_style","element_id":"demo","gap_width_pct":40}
{"op":"update_chart_style","element_id":"demo","gap_width_pct":65}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar | always
{"op":"update_chart_style","element_id":"demo","gap_width_pct":59}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut | always
{"op":"update_chart_style","element_id":"demo","reverse_series":true}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute | series
{"op":"add_decoration","element_id":"demo","kind":"axis_break","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"bracket","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"difference","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"series_bracket","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"series_difference","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"value_line","series_idx":1}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, next_year | series
{"op":"add_decoration","element_id":"demo","kind":"cagr","series_idx":1}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut, scatter, bubble, gantt, forest_plot, kaplan_meier, next_year | cagr
{"op":"remove_decoration","element_id":"demo","deco_id":1}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut, scatter, bubble, gantt, forest_plot, kaplan_meier, next_year | difference
{"op":"remove_decoration","element_id":"demo","deco_id":2}
{"op":"update_decoration","element_id":"demo","deco_id":2,"style":"arms"}
{"op":"update_decoration","element_id":"demo","deco_id":2,"style":"curve"}
{"op":"update_decoration","element_id":"demo","deco_id":2,"unit":"abs"}
{"op":"update_decoration","element_id":"demo","deco_id":2,"unit":"pct"}
{"op":"update_decoration","element_id":"demo","deco_id":2,"unit":"pp"}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut, scatter, bubble, gantt, forest_plot, kaplan_meier, next_year | axis_break
{"op":"remove_decoration","element_id":"demo","deco_id":3}
{"op":"update_decoration","element_id":"demo","deco_id":3,"style":"diagonal"}
{"op":"update_decoration","element_id":"demo","deco_id":3,"style":"straight"}
{"op":"update_decoration","element_id":"demo","deco_id":3,"style":"wavy"}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut, scatter, bubble, gantt, forest_plot, kaplan_meier, next_year | value_line
{"op":"remove_decoration","element_id":"demo","deco_id":4}
@ stacked_column, stacked_bar, stacked100_column, stacked100_bar, clustered_column, clustered_bar, line, area, combo, waterfall, waterfall_bar, mekko, mekko_absolute, pie, doughnut, scatter, bubble, gantt, forest_plot, kaplan_meier, next_year | gantt
{"op":"remove_decoration","element_id":"demo","deco_id":5}
{"op":"update_decoration","element_id":"demo","deco_id":5,"style":"band"}
{"op":"update_decoration","element_id":"demo","deco_id":5,"style":"bar"}
{"op":"update_decoration","element_id":"demo","deco_id":5,"style":"bracket"}
{"op":"update_decoration","element_id":"demo","deco_id":5,"style":"chevron"}
{"op":"update_decoration","element_id":"demo","deco_id":5,"style":"diamond"}
{"op":"update_decoration","element_id":"demo","deco_id":5,"style":"triangle"}
@ waterfall | always
{"op":"update_chart_style","element_id":"demo","upside_down":false}
@ mekko, mekko_absolute | always
{"op":"update_chart_style","element_id":"demo","mekko_absolute":false}
{"op":"update_chart_style","element_id":"demo","mekko_absolute":true}
@ mekko, mekko_absolute, pie, doughnut | always
{"op":"update_chart_style","element_id":"demo","other_pct":0}
{"op":"update_chart_style","element_id":"demo","other_pct":10}
{"op":"update_chart_style","element_id":"demo","other_pct":2}
{"op":"update_chart_style","element_id":"demo","other_pct":5}
@ scatter, bubble | always
{"op":"set_chart_option","element_id":"demo","id":"quadrants","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"quadrants","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"quadrants","choice":2}
{"op":"set_chart_option","element_id":"demo","id":"trend","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"trend","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"trend","choice":2}
{"op":"set_chart_option","element_id":"demo","id":"trend","choice":3}
{"op":"set_chart_option","element_id":"demo","id":"trend","choice":4}
{"op":"set_chart_option","element_id":"demo","id":"x_axis","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"x_axis","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"x_axis","choice":2}
{"op":"set_chart_option","element_id":"demo","id":"x_axis","choice":3}
{"op":"set_chart_option","element_id":"demo","id":"y_axis","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"y_axis","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"y_axis","choice":2}
{"op":"set_chart_option","element_id":"demo","id":"y_axis","choice":3}
@ scatter | always
{"op":"set_chart_option","element_id":"demo","id":"r2","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"r2","choice":1}
@ bubble | always
{"op":"set_chart_option","element_id":"demo","id":"size_key","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"size_key","choice":1}
@ gantt | no series
{"op":"add_decoration","element_id":"demo","kind":"gantt_band","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"gantt_bar","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"gantt_bracket","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"gantt_chevron","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"gantt_diamond","series_idx":null}
{"op":"add_decoration","element_id":"demo","kind":"gantt_triangle","series_idx":null}
@ gantt | always
{"op":"set_chart_option","element_id":"demo","id":"milestone_lines","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"milestone_lines","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"range","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"range","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"scale","choice":2}
{"op":"set_chart_option","element_id":"demo","id":"scale","choice":3}
{"op":"set_chart_option","element_id":"demo","id":"scale","choice":4}
{"op":"set_chart_option","element_id":"demo","id":"today","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"today","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"weekends","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"weekends","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":10}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":11}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":2}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":3}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":4}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":5}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":6}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":7}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":8}
{"op":"set_chart_option","element_id":"demo","id":"year_start","choice":9}
@ gantt, next_year | always
{"op":"set_chart_option","element_id":"demo","id":"scale","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"scale","choice":1}
@ gantt | series
{"op":"add_decoration","element_id":"demo","kind":"gantt_band","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"gantt_bar","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"gantt_bracket","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"gantt_chevron","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"gantt_diamond","series_idx":1}
{"op":"add_decoration","element_id":"demo","kind":"gantt_triangle","series_idx":1}
@ forest_plot | always
{"op":"set_chart_option","element_id":"demo","id":"forest_axis","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"forest_axis","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"forest_better","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"forest_better","choice":1}
@ next_year | always
{"op":"set_chart_option","element_id":"demo","id":"unheard_of","choice":0}
{"op":"set_chart_option","element_id":"demo","id":"unheard_of","choice":1}
{"op":"set_chart_option","element_id":"demo","id":"unheard_of","choice":2}
@ text box, odd values, several fonts and sizes, box of a grid, Harvey ball, ball with 5 parts and a cross, table cell with a tick | always
{"op":"set_font","shape_ids":[7],"font_name":"Aptos"}
{"op":"set_font","shape_ids":[7],"font_name":"Arial"}
{"op":"set_font","shape_ids":[7],"font_name":"Calibri"}
{"op":"set_font","shape_ids":[7],"font_name":"Georgia"}
{"op":"set_font","shape_ids":[7],"font_name":"Helvetica Neue"}
{"op":"set_font","shape_ids":[7],"font_size_pt":10}
{"op":"set_font","shape_ids":[7],"font_size_pt":12}
{"op":"set_font","shape_ids":[7],"font_size_pt":14}
{"op":"set_font","shape_ids":[7],"font_size_pt":18}
{"op":"set_font","shape_ids":[7],"font_size_pt":24}
{"op":"set_font","shape_ids":[7],"font_size_pt":32}
@ text box, odd values, several fonts and sizes, picture, box of a grid, Harvey ball, ball with 5 parts and a cross, table cell with a tick | always
{"op":"set_line_style","shape_ids":[7],"rgb":null,"weight_pt":0.0,"dash_style":null}
{"op":"set_line_style","shape_ids":[7],"rgb":null,"weight_pt":1.0,"dash_style":1}
{"op":"set_line_style","shape_ids":[7],"rgb":null,"weight_pt":2.0,"dash_style":1}
{"op":"set_line_style","shape_ids":[7],"rgb":null,"weight_pt":null,"dash_style":3}
{"op":"set_line_style","shape_ids":[7],"rgb":null,"weight_pt":null,"dash_style":4}
@ odd values | always
{"op":"set_font","shape_ids":[7],"font_name":"Impact"}
{"op":"set_font","shape_ids":[7],"font_size_pt":10.5}
{"op":"set_line_style","shape_ids":[7],"rgb":null,"weight_pt":2.25,"dash_style":1}
@ box of a grid, Harvey ball, ball with 5 parts and a cross, table cell with a tick | always
{"op":"symbol","shape_ids":[7],"edit":"ball"}
{"op":"symbol","shape_ids":[7],"edit":"checkbox"}
@ Harvey ball, ball with 5 parts and a cross, table cell with a tick | always
{"op":"symbol","shape_ids":[7],"edit":"other_kind"}
@ Harvey ball, ball with 5 parts and a cross | always
{"op":"symbol","shape_ids":[7],"edit":{"parts":10}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":11}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":12}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":2}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":3}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":4}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":5}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":6}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":7}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":8}}
{"op":"symbol","shape_ids":[7],"edit":{"parts":9}}
@ table cell with a tick | always
{"op":"table","shape_ids":[7],"edit":"shade"}
{"op":"table","shape_ids":[7],"edit":"sort_down"}
{"op":"table","shape_ids":[7],"edit":"sort_up"}
"""#
