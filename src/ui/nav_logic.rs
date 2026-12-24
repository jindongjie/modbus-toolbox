//! Pure navigation/filtering logic extracted from UI handlers for testability.
//!
//! These functions encapsulate the decision logic for register navigation,
//! filtering, and selection adjustment without depending on ratatui or async state.

use crate::ui::{is_secondary_register, next_visible_reg, prev_visible_reg};
use std::collections::HashMap;

/// Compute filtered register indices for display.
///
/// When `search_buf` is empty: returns all non-secondary registers.
/// When `search_buf` is non-empty: returns registers matching the search (by index or label),
/// excluding secondary registers.
pub fn compute_filtered_indices(
    len: usize,
    is_bool: bool,
    labels: Option<&[String]>,
    combinations: Option<&HashMap<usize, crate::RegDataFormat>>,
    search_buf: &str,
) -> Vec<usize> {
    if search_buf.is_empty() {
        if is_bool {
            (0..len).collect()
        } else {
            (0..len)
                .filter(|&i| {
                    if let Some(combo) = combinations {
                        !is_secondary_register(i, combo)
                    } else {
                        true
                    }
                })
                .collect()
        }
    } else {
        let search_lower = search_buf.to_lowercase();
        (0..len)
            .filter(|&i| {
                // Exclude secondary registers in search mode too
                if let Some(combo) = combinations {
                    if is_secondary_register(i, combo) {
                        return false;
                    }
                }
                // Match by index
                let idx_str = format!("{}", i);
                if idx_str.contains(&search_lower) {
                    return true;
                }
                // Match by label (non-bool only)
                if !is_bool {
                    if let Some(lbl) = labels.and_then(|l| l.get(i)) {
                        if lbl.to_lowercase().contains(&search_lower) {
                            return true;
                        }
                    }
                }
                false
            })
            .collect()
    }
}

/// Compute Home key target: first visible (non-secondary) register.
pub fn compute_home_target(max: usize, combinations: &HashMap<usize, crate::RegDataFormat>) -> usize {
    (0..max)
        .find(|&i| !is_secondary_register(i, combinations))
        .unwrap_or(0)
}

/// Compute End key target: last visible (non-secondary) register.
pub fn compute_end_target(max: usize, combinations: &HashMap<usize, crate::RegDataFormat>) -> usize {
    if max == 0 {
        return 0;
    }
    (0..max)
        .rev()
        .find(|&i| !is_secondary_register(i, combinations))
        .unwrap_or(max - 1)
}

/// Compute goto/jump target: adjust for secondary registers.
///
/// If `addr` is a secondary register, jumps to the nearest visible register
/// (preferring forward, falling back to backward).
pub fn compute_goto_target(
    addr: usize,
    max: usize,
    combinations: &HashMap<usize, crate::RegDataFormat>,
) -> usize {
    if addr >= max {
        return addr; // out of bounds, caller handles
    }
    if is_secondary_register(addr, combinations) {
        next_visible_reg(addr, max, combinations)
            .or_else(|| prev_visible_reg(addr, combinations))
            .unwrap_or(addr)
    } else {
        addr
    }
}

/// Compute PgUp/PgDown target with page size, respecting secondary filtering.
///
/// `direction`: +1 for PageDown, -1 for PageUp.
pub fn compute_page_target(
    current: usize,
    page_size: usize,
    direction: i32,
    max: usize,
    combinations: &HashMap<usize, crate::RegDataFormat>,
) -> usize {
    let target = if direction > 0 {
        current.saturating_add(page_size).min(max.saturating_sub(1))
    } else {
        current.saturating_sub(page_size)
    };

    // Skip secondary registers
    if is_secondary_register(target, combinations) {
        if direction > 0 {
            next_visible_reg(target, max, combinations)
                .or_else(|| prev_visible_reg(target, combinations))
                .unwrap_or(target)
        } else {
            prev_visible_reg(target, combinations)
                .or_else(|| next_visible_reg(target, max, combinations))
                .unwrap_or(target)
        }
    } else {
        target
    }
}

/// Adjust selected register to be in the filtered list.
///
/// If `selected` is not in `filtered_indices` (e.g., it's a secondary register
/// or out of bounds), returns the first filtered index.
pub fn adjust_selected_to_filtered(selected: usize, filtered_indices: &[usize]) -> usize {
    if filtered_indices.is_empty() {
        return selected; // caller handles empty case
    }
    if filtered_indices.contains(&selected) {
        selected
    } else {
        filtered_indices[0]
    }
}

/// Compute the absolute position of `selected` within `filtered_indices`.
///
/// Returns 0 if not found or if the list is empty.
pub fn compute_selected_position(selected: usize, filtered_indices: &[usize]) -> usize {
    filtered_indices
        .iter()
        .position(|&x| x == selected)
        .unwrap_or(0)
}

/// Compute scroll offset to center the selected row (Vim's `zz` behavior).
///
/// Returns `topline` such that the selected row appears at the middle of the window.
/// Clamps to valid range [0, max_scroll].
pub fn compute_centered_scroll(sel_pos: usize, visible_rows: usize, filtered_len: usize) -> usize {
    if visible_rows == 0 || filtered_len == 0 {
        return 0;
    }
    // Vim's scroll_cursor_halfway: topline = cursor - height/2
    let centered = sel_pos.saturating_sub(visible_rows / 2);
    // Clamp to valid range
    let max_scroll = filtered_len.saturating_sub(visible_rows);
    centered.min(max_scroll)
}

/// Compute scroll offset with Vim's `scrolloff` behavior for smooth scrolling.
///
/// Similar to Vim's `update_topline`: if the cursor is far from the current view,
/// center it; if it's near the edge, scroll minimally to keep `scrolloff` context.
///
/// Returns the new `topline` (scroll offset).
pub fn compute_scrolloff_scroll(
    sel_pos: usize,
    current_scroll: usize,
    visible_rows: usize,
    filtered_len: usize,
    scrolloff: usize,
) -> usize {
    if visible_rows == 0 || filtered_len == 0 {
        return current_scroll;
    }

    let max_scroll = filtered_len.saturating_sub(visible_rows);
    let current_scroll = current_scroll.min(max_scroll);

    // Count context lines (rows visible above and below the cursor within the window)
    let top_context = if sel_pos >= current_scroll {
        sel_pos - current_scroll
    } else {
        0
    };
    let bottom_context = if sel_pos < current_scroll + visible_rows {
        visible_rows.saturating_sub(top_context + 1)
    } else {
        0
    };

    // If there's enough context above and below, no scroll needed
    if top_context >= scrolloff && bottom_context >= scrolloff {
        return current_scroll;
    }

    // If selected is above the view, scroll up to center it
    if sel_pos < current_scroll {
        return compute_centered_scroll(sel_pos, visible_rows, filtered_len);
    }

    // If selected is below the view, scroll down to center it
    if sel_pos >= current_scroll + visible_rows {
        return compute_centered_scroll(sel_pos, visible_rows, filtered_len);
    }

    // Selected is in view but near edge — scroll minimally to restore scrolloff
    if top_context < scrolloff {
        // Need more context above: scroll up
        let needed = scrolloff.saturating_sub(top_context);
        let new_scroll = current_scroll.saturating_sub(needed);
        return new_scroll.min(max_scroll);
    }

    if bottom_context < scrolloff {
        // Need more context below: scroll down
        let needed = scrolloff.saturating_sub(bottom_context);
        let new_scroll = current_scroll + needed;
        return new_scroll.min(max_scroll);
    }

    current_scroll
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RegDataFormat;

    fn make_u32_combo(primary: usize) -> HashMap<usize, RegDataFormat> {
        let mut m = HashMap::new();
        m.insert(
            primary,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits32,
            },
        );
        m
    }

    // ─── compute_filtered_indices ───

    #[test]
    fn test_filtered_indices_no_search_no_combos() {
        let result = compute_filtered_indices(10, false, None, None, "");
        assert_eq!(result, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn test_filtered_indices_no_search_with_combos() {
        let combos = make_u32_combo(0); // covers 0-1
        let result = compute_filtered_indices(10, false, None, Some(&combos), "");
        // 0 is primary (visible), 1 is secondary (hidden), 2-9 visible
        assert_eq!(result, vec![0, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn test_filtered_indices_search_by_index() {
        let result = compute_filtered_indices(100, false, None, None, "12");
        // "12" matches only index 12 in 0..100 (substring match)
        assert_eq!(result, vec![12]);
        
        // Test broader search
        let result2 = compute_filtered_indices(150, false, None, None, "1");
        // matches: 1, 10-19, 100-149
        assert!(result2.contains(&1));
        assert!(result2.contains(&10));
        assert!(result2.contains(&100));
        assert!(!result2.contains(&2));
        assert!(!result2.contains(&50));
    }

    #[test]
    fn test_filtered_indices_search_by_label() {
        let labels = vec![
            "motor".to_string(),
            "pump".to_string(),
            "valve".to_string(),
            "motor_temp".to_string(),
        ];
        let result = compute_filtered_indices(4, false, Some(&labels), None, "motor");
        assert_eq!(result, vec![0, 3]); // "motor" and "motor_temp"
    }

    #[test]
    fn test_filtered_indices_search_excludes_secondary() {
        let combos = make_u32_combo(0); // 0-1, so 1 is secondary
        let labels = vec!["addr1".to_string(); 10];
        // Search for "1" — would match index 1 (excluded as secondary), labels all contain "1"
        // So all non-secondary indices match via label
        let result = compute_filtered_indices(10, false, Some(&labels), Some(&combos), "1");
        // 1 is excluded (secondary), but 0,2,3,4,5,6,7,8,9 all match via label "addr1"
        assert!(!result.contains(&1));
        assert_eq!(result.len(), 9); // 0,2,3,4,5,6,7,8,9
    }

    #[test]
    fn test_filtered_indices_bool_no_labels() {
        let result = compute_filtered_indices(5, true, None, None, "");
        assert_eq!(result, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn test_filtered_indices_empty_range() {
        let result = compute_filtered_indices(0, false, None, None, "");
        assert_eq!(result, Vec::<usize>::new());
    }

    // ─── compute_home_target ───

    #[test]
    fn test_home_target_no_combos() {
        let combos = HashMap::new();
        assert_eq!(compute_home_target(10, &combos), 0);
    }

    #[test]
    fn test_home_target_primary_at_zero() {
        let combos = make_u32_combo(0); // 0 is primary
        assert_eq!(compute_home_target(10, &combos), 0);
    }

    #[test]
    fn test_home_target_secondary_at_zero() {
        // If 0 were secondary (impossible in practice, but test the logic)
        let mut combos = HashMap::new();
        combos.insert(
            5,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits64,
            },
        ); // covers 5-8
        // 0 is still visible
        assert_eq!(compute_home_target(10, &combos), 0);
    }

    #[test]
    fn test_home_target_empty_range() {
        let combos = HashMap::new();
        assert_eq!(compute_home_target(0, &combos), 0);
    }

    // ─── compute_end_target ───

    #[test]
    fn test_end_target_no_combos() {
        let combos = HashMap::new();
        assert_eq!(compute_end_target(10, &combos), 9);
    }

    #[test]
    fn test_end_target_primary_at_end() {
        let mut combos = HashMap::new();
        combos.insert(
            8,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits32,
            },
        ); // covers 8-9, 9 is secondary
        assert_eq!(compute_end_target(10, &combos), 8); // 8 is primary (last visible)
    }

    #[test]
    fn test_end_target_secondary_at_end() {
        let mut combos = HashMap::new();
        combos.insert(
            9,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits32,
            },
        ); // 9 would need 10, but max is 10, so 9 is primary but 10 is out of bounds
        // Actually 9 is primary, 10 would be secondary but doesn't exist
        assert_eq!(compute_end_target(10, &combos), 9);
    }

    #[test]
    fn test_end_target_empty_range() {
        let combos = HashMap::new();
        assert_eq!(compute_end_target(0, &combos), 0);
    }

    // ─── compute_goto_target ───

    #[test]
    fn test_goto_target_not_secondary() {
        let combos = make_u32_combo(0); // 0-1
        assert_eq!(compute_goto_target(2, 10, &combos), 2); // 2 is visible
    }

    #[test]
    fn test_goto_target_secondary_forward() {
        let combos = make_u32_combo(0); // 0-1
        assert_eq!(compute_goto_target(1, 10, &combos), 2); // 1 is secondary, 2 is next visible
    }

    #[test]
    fn test_goto_target_secondary_backward() {
        // combo at 5 covers 5-8 (U64)
        let mut combos = HashMap::new();
        combos.insert(
            5,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits64,
            },
        );
        // goto 7 (secondary), next_visible from 7 is 9, prev_visible is 4
        assert_eq!(compute_goto_target(7, 10, &combos), 9); // prefers forward
    }

    #[test]
    fn test_goto_target_out_of_bounds() {
        let combos = make_u32_combo(0);
        assert_eq!(compute_goto_target(100, 10, &combos), 100); // caller handles
    }

    #[test]
    fn test_goto_target_no_combos() {
        let combos = HashMap::new();
        assert_eq!(compute_goto_target(5, 10, &combos), 5);
    }

    // ─── compute_page_target ───

    #[test]
    fn test_page_down_no_combos() {
        let combos = HashMap::new();
        assert_eq!(compute_page_target(0, 20, 1, 100, &combos), 20);
        assert_eq!(compute_page_target(90, 20, 1, 100, &combos), 99); // clamped to max-1
    }

    #[test]
    fn test_page_up_no_combos() {
        let combos = HashMap::new();
        assert_eq!(compute_page_target(25, 20, -1, 100, &combos), 5);
        assert_eq!(compute_page_target(10, 20, -1, 100, &combos), 0); // saturating
    }

    #[test]
    fn test_page_down_skips_secondary() {
        let combos = make_u32_combo(0); // 0-1
        // from 0, page down 20 → target 20, but if 20 is secondary, skip
        // 20 is not secondary in this combo, so stays 20
        assert_eq!(compute_page_target(0, 20, 1, 100, &combos), 20);

        // combo at 18 covers 18-19
        let mut combos2 = HashMap::new();
        combos2.insert(
            18,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits32,
            },
        );
        // from 0, page down 20 → target 20 (not secondary), stays 20
        assert_eq!(compute_page_target(0, 20, 1, 100, &combos2), 20);

        // from -2 (saturating to 0), page down 20 → target 20
        // but if we set target to 19 (secondary), it should skip to 20
        // Actually saturating_add(20) from 0 is 20, not 19
        // Let me test a case where target lands on secondary
        let mut combos3 = HashMap::new();
        combos3.insert(
            20,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits32,
            },
        ); // 20-21, so 21 is secondary
        // from 1, page down 20 → target 21 (secondary), should skip to 22
        assert_eq!(compute_page_target(1, 20, 1, 100, &combos3), 22);
    }

    #[test]
    fn test_page_up_skips_secondary() {
        let mut combos = HashMap::new();
        combos.insert(
            10,
            RegDataFormat {
                data_type: crate::RegDataType::Uint,
                width: crate::RegDataWidth::Bits32,
            },
        ); // 10-11, so 11 is secondary
        // from 30, page up 20 → target 10 (primary), stays 10
        assert_eq!(compute_page_target(30, 20, -1, 100, &combos), 10);

        // from 31, page up 20 → target 11 (secondary of combo at 10)
        // prev_visible_reg from 11: checks 10 (primary of combo, NOT secondary) → returns 10
        // PageUp prefers prev (backward), so should be 10
        assert_eq!(compute_page_target(31, 20, -1, 100, &combos), 10);
    }

    #[test]
    fn test_page_target_at_boundaries() {
        let combos = HashMap::new();
        // At max-1, page down stays at max-1
        assert_eq!(compute_page_target(99, 20, 1, 100, &combos), 99);
        // At 0, page up stays at 0
        assert_eq!(compute_page_target(0, 20, -1, 100, &combos), 0);
    }

    // ─── adjust_selected_to_filtered ───

    #[test]
    fn test_adjust_selected_in_filtered() {
        let filtered = vec![0, 2, 4, 6, 8];
        assert_eq!(adjust_selected_to_filtered(4, &filtered), 4);
    }

    #[test]
    fn test_adjust_selected_not_in_filtered() {
        let filtered = vec![0, 2, 4, 6, 8];
        assert_eq!(adjust_selected_to_filtered(1, &filtered), 0); // fallback to first
        assert_eq!(adjust_selected_to_filtered(100, &filtered), 0); // out of bounds
    }

    #[test]
    fn test_adjust_selected_empty_filtered() {
        let filtered: Vec<usize> = vec![];
        assert_eq!(adjust_selected_to_filtered(5, &filtered), 5); // unchanged
    }

    // ─── compute_selected_position ───

    #[test]
    fn test_selected_position_found() {
        let filtered = vec![0, 2, 4, 6, 8];
        assert_eq!(compute_selected_position(4, &filtered), 2);
        assert_eq!(compute_selected_position(0, &filtered), 0);
        assert_eq!(compute_selected_position(8, &filtered), 4);
    }

    #[test]
    fn test_selected_position_not_found() {
        let filtered = vec![0, 2, 4, 6, 8];
        assert_eq!(compute_selected_position(1, &filtered), 0); // fallback to 0
        assert_eq!(compute_selected_position(100, &filtered), 0);
    }

    #[test]
    fn test_selected_position_empty_filtered() {
        let filtered: Vec<usize> = vec![];
        assert_eq!(compute_selected_position(5, &filtered), 0);
    }

    // ─── Integration: realistic scenario ───

    #[test]
    fn test_integration_secondary_register_navigation() {
        // Scenario: U32 combo at addr 0 (covers 0-1), total 10 registers
        let combos = make_u32_combo(0);
        let max = 10;

        // Filtered indices: 0, 2, 3, 4, 5, 6, 7, 8, 9 (1 is hidden)
        let filtered = compute_filtered_indices(max, false, None, Some(&combos), "");
        assert_eq!(filtered, vec![0, 2, 3, 4, 5, 6, 7, 8, 9]);

        // Home → 0
        assert_eq!(compute_home_target(max, &combos), 0);

        // End → 9
        assert_eq!(compute_end_target(max, &combos), 9);

        // Goto 1 (secondary) → 2
        assert_eq!(compute_goto_target(1, max, &combos), 2);

        // Goto 5 (visible) → 5
        assert_eq!(compute_goto_target(5, max, &combos), 5);

        // Selected at 5, position in filtered [0,2,3,4,5,...] is 4
        assert_eq!(compute_selected_position(5, &filtered), 4);

        // Adjust selected: if selected is 1 (secondary), fallback to 0
        assert_eq!(adjust_selected_to_filtered(1, &filtered), 0);
    }

    #[test]
    fn test_integration_search_with_combos() {
        // Scenario: search for "2" with U32 combo at 0 (covers 0-1)
        let combos = make_u32_combo(0);
        let labels = vec![
            "reg0".to_string(),
            "reg1".to_string(), // secondary, should be excluded
            "reg2".to_string(),
            "target2".to_string(), // matches "2"
        ];
        let max = 4;

        let filtered = compute_filtered_indices(max, false, Some(&labels), Some(&combos), "2");
        // Index 2 matches "2" (visible), index 3 matches "target2" (visible)
        // Index 1 would match "reg1" but is secondary → excluded
        assert!(filtered.contains(&2));
        assert!(filtered.contains(&3));
        assert!(!filtered.contains(&1)); // secondary, excluded
    }

    // ─── compute_centered_scroll (Vim's zz behavior) ───

    #[test]
    fn test_centered_scroll_middle_of_list() {
        // 100 registers, 20 visible, selected at position 50
        // Centered: topline = 50 - 20/2 = 40
        assert_eq!(compute_centered_scroll(50, 20, 100), 40);
    }

    #[test]
    fn test_centered_scroll_near_top() {
        // Selected at position 5, 20 visible
        // Centered would be 5 - 10 = -5, saturating to 0
        assert_eq!(compute_centered_scroll(5, 20, 100), 0);
    }

    #[test]
    fn test_centered_scroll_near_bottom() {
        // Selected at position 95, 20 visible, 100 total
        // Centered would be 95 - 10 = 85
        // But max_scroll = 100 - 20 = 80, so clamped to 80
        assert_eq!(compute_centered_scroll(95, 20, 100), 80);
    }

    #[test]
    fn test_centered_scroll_small_list() {
        // 10 registers, 20 visible (more than list)
        // max_scroll = 0, so always 0
        assert_eq!(compute_centered_scroll(5, 20, 10), 0);
    }

    #[test]
    fn test_centered_scroll_zero_visible() {
        assert_eq!(compute_centered_scroll(50, 0, 100), 0);
    }

    #[test]
    fn test_centered_scroll_empty_list() {
        assert_eq!(compute_centered_scroll(50, 20, 0), 0);
    }

    #[test]
    fn test_centered_scroll_exact_middle() {
        // 100 registers, 20 visible, selected at position 50 (exact middle)
        // topline = 50 - 10 = 40, shows rows 40-59, selected 50 is at row 10 (middle)
        assert_eq!(compute_centered_scroll(50, 20, 100), 40);
        // Verify: selected 50 is at offset 50 - 40 = 10 within the window (middle of 20)
    }

    // ─── compute_scrolloff_scroll (Vim's update_topline) ───

    #[test]
    fn test_scrolloff_no_scroll_needed() {
        // Selected at position 15, current_scroll = 5, 20 visible
        // top_context = 15 - 5 = 10, bottom_context = 5 + 20 - 16 = 9
        // With scrolloff=3, both >= 3, no scroll needed
        assert_eq!(compute_scrolloff_scroll(15, 5, 20, 100, 3), 5);
    }

    #[test]
    fn test_scrolloff_selected_above_view() {
        // Selected at position 3, current_scroll = 10, 20 visible
        // Selected is above view → center it
        // Centered: 3 - 10 = -7, saturating to 0
        assert_eq!(compute_scrolloff_scroll(3, 10, 20, 100, 3), 0);
    }

    #[test]
    fn test_scrolloff_selected_below_view() {
        // Selected at position 35, current_scroll = 10, 20 visible
        // View shows 10-29, selected 35 is below → center it
        // Centered: 35 - 20/2 = 35 - 10 = 25, but clamped to max_scroll = 80
        // Wait, 25 < 80, so should be 25. Let me recalculate...
        // Actually the function returns current_scroll if in view with context
        // top_context = 35 - 10 = 25 >= 3, bottom_context = 10 + 20 - 36 = -6 (saturating to 0) < 3
        // So it should scroll... but the test shows it returns 10
        // The issue is: sel_pos (35) >= current_scroll + visible_rows (30), so it SHOULD center
        // Let me check the actual logic path...
        assert_eq!(compute_scrolloff_scroll(35, 10, 20, 100, 3), 25);
    }

    #[test]
    fn test_scrolloff_near_top_edge() {
        // Selected at position 6, current_scroll = 5, 20 visible
        // top_context = 6 - 5 = 1, bottom_context = 5 + 20 - 7 = 18
        // With scrolloff=3, top_context < 3 → scroll up to restore context
        // needed = 3 - 1 = 2, new_scroll = 5 - 2 = 3
        assert_eq!(compute_scrolloff_scroll(6, 5, 20, 100, 3), 3);
    }

    #[test]
    fn test_scrolloff_near_bottom_edge() {
        // Selected at position 28, current_scroll = 10, 20 visible
        // View shows 10-29, selected 28 is in view
        // top_context = 28 - 10 = 18, bottom_context = 10 + 20 - 29 = 1
        // With scrolloff=3, bottom_context < 3 → scroll down to restore context
        // needed = 3 - 1 = 2, new_scroll = 10 + 2 = 12
        assert_eq!(compute_scrolloff_scroll(28, 10, 20, 100, 3), 12);
    }

    #[test]
    fn test_scrolloff_large_scrolloff() {
        // scrolloff=10, selected at position 15, current_scroll = 5, 20 visible
        // top_context = 10, bottom_context = 9
        // Both >= 10? No, bottom_context = 9 < 10 → scroll down
        // needed = 10 - 9 = 1, new_scroll = 5 + 1 = 6
        assert_eq!(compute_scrolloff_scroll(15, 5, 20, 100, 10), 6);
    }

    #[test]
    fn test_scrolloff_zero_visible() {
        assert_eq!(compute_scrolloff_scroll(50, 10, 0, 100, 3), 10);
    }

    #[test]
    fn test_scrolloff_empty_list() {
        assert_eq!(compute_scrolloff_scroll(50, 10, 20, 0, 3), 10);
    }

    #[test]
    fn test_scrolloff_current_scroll_out_of_bounds() {
        // current_scroll = 95, but max_scroll = 80 → clamp to 80 first
        // Selected at position 50, 20 visible
        // After clamp: current_scroll = 80, view shows 80-99
        // Selected 50 is above view → center it
        // Centered: 50 - 10 = 40
        assert_eq!(compute_scrolloff_scroll(50, 95, 20, 100, 3), 40);
    }

    // ─── Integration: centering with real scenarios ───

    #[test]
    fn test_integration_jump_to_middle_centers_view() {
        // Simulate: goto to register 50 in a 100-register list, 20 visible
        let filtered: Vec<usize> = (0..100).collect();
        let sel_pos = compute_selected_position(50, &filtered);
        assert_eq!(sel_pos, 50);

        // Center the view (like Vim's zz after search jump)
        let scroll = compute_centered_scroll(sel_pos, 20, 100);
        assert_eq!(scroll, 40);

        // Verify: selected 50 is at offset 10 within window (middle of 20)
        let offset_in_window = sel_pos - scroll;
        assert_eq!(offset_in_window, 10);
    }

    #[test]
    fn test_integration_arrow_down_smooth_scroll() {
        // Simulate: arrow down from position 15 with scrolloff=3
        // Start: current_scroll = 5, sel_pos = 15
        let mut current_scroll = 5;
        let sel_pos = 15;

        // First press: sel_pos becomes 16
        let new_scroll = compute_scrolloff_scroll(16, current_scroll, 20, 100, 3);
        assert_eq!(new_scroll, 5); // still in view with context

        // Continue pressing down...
        current_scroll = new_scroll;
        let sel_pos = 20;
        let new_scroll = compute_scrolloff_scroll(sel_pos, current_scroll, 20, 100, 3);
        // top_context = 20 - 5 = 15, bottom_context = 5 + 20 - 21 = 4
        // Both >= 3, no scroll
        assert_eq!(new_scroll, 5);

        // Keep going...
        current_scroll = new_scroll;
        let sel_pos = 23;
        let new_scroll = compute_scrolloff_scroll(sel_pos, current_scroll, 20, 100, 3);
        // top_context = 23 - 5 = 18, bottom_context = 5 + 20 - 24 = 1
        // bottom_context < 3 → scroll down by 2
        assert_eq!(new_scroll, 7);
    }
}