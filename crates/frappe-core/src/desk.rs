//! The fixed data of Frappe's desk query helpers that RFrappe's `frappe-py` desk modules use
//! (BOT-03 batch 5a): stock's operator and parameter lists, the Event statement text and the
//! lists `UserPermissions` starts with. Pure data, so it is tested here.

/// `get_filters_cond`'s operators (frappe:frappe/desk/reportview.py:1047-1060), in stock's order.
pub const FILTER_OPERATORS: [&str; 12] = [
    "=", ">", "<", ">=", "<=", "!=", "like", "not like", "in", "not in", "between", "is",
];

/// `DISALLOWED_PARAMS` (frappe:frappe/desk/reportview.py:24).
pub const DISALLOWED_PARAMS: [&str; 7] = [
    "cmd",
    "data",
    "ignore_permissions",
    "view",
    "user",
    "csrf_token",
    "join",
];

/// `PAGE_LENGTH_FOR_LINK_VALIDATION` (frappe:frappe/desk/search.py:20).
pub const PAGE_LENGTH_FOR_LINK_VALIDATION: i64 = 25_000;

/// The weekday columns of Event (frappe:frappe/desk/doctype/event/event.py:34).
pub const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// The lists `UserPermissions.__init__` starts empty (frappe:frappe/utils/user.py:30-46).
pub const LISTS: [&str; 17] = [
    "all_read",
    "can_create",
    "can_select",
    "can_read",
    "can_write",
    "can_submit",
    "can_cancel",
    "can_delete",
    "can_search",
    "can_get_report",
    "can_import",
    "can_export",
    "can_print",
    "can_email",
    "allow_modules",
    "permitted_modules",
    "in_create",
];

/// The statement of event.py:370-432, as stock formats it.
pub fn events_sql(tables: &str, filter_condition: &str, for_reminder: bool) -> String {
    let reminder = if for_reminder {
        "AND `tabEvent`.send_reminder = 1"
    } else {
        ""
    };
    format!(
        "\n\t\tSELECT `tabEvent`.name,\n\t\t\t\t`tabEvent`.subject,\n\t\t\t\t`tabEvent`.description,\n\t\t\t\t`tabEvent`.color,\n\t\t\t\t`tabEvent`.starts_on,\n\t\t\t\t`tabEvent`.ends_on,\n\t\t\t\t`tabEvent`.owner,\n\t\t\t\t`tabEvent`.all_day,\n\t\t\t\t`tabEvent`.event_type,\n\t\t\t\t`tabEvent`.repeat_this_event,\n\t\t\t\t`tabEvent`.repeat_on,\n\t\t\t\t`tabEvent`.repeat_till,\n\t\t\t\t`tabEvent`.monday,\n\t\t\t\t`tabEvent`.tuesday,\n\t\t\t\t`tabEvent`.wednesday,\n\t\t\t\t`tabEvent`.thursday,\n\t\t\t\t`tabEvent`.friday,\n\t\t\t\t`tabEvent`.saturday,\n\t\t\t\t`tabEvent`.sunday\n\t\tFROM {tables}\n\t\tWHERE (\n\t\t\t\t(\n\t\t\t\t\t(date(`tabEvent`.starts_on) BETWEEN date(%(start)s) AND date(%(end)s))\n\t\t\t\t\tOR (date(`tabEvent`.ends_on) BETWEEN date(%(start)s) AND date(%(end)s))\n\t\t\t\t\tOR (\n\t\t\t\t\t\tdate(`tabEvent`.starts_on) <= date(%(start)s)\n\t\t\t\t\t\tAND date(`tabEvent`.ends_on) >= date(%(end)s)\n\t\t\t\t\t)\n\t\t\t\t)\n\t\t\t\tOR (\n\t\t\t\t\tdate(`tabEvent`.starts_on) <= date(%(start)s)\n\t\t\t\t\tAND `tabEvent`.repeat_this_event=1\n\t\t\t\t\tAND coalesce(`tabEvent`.repeat_till, '3000-01-01') > date(%(start)s)\n\t\t\t\t)\n\t\t\t)\n\t\t{reminder}\n\t\t{filter_condition}\n\t\tAND (\n\t\t\t\t`tabEvent`.event_type='Public'\n\t\t\t\tOR `tabEvent`.owner=%(user)s\n\t\t\t\tOR EXISTS(\n\t\t\t\t\tSELECT `tabDocShare`.name\n\t\t\t\t\tFROM `tabDocShare`\n\t\t\t\t\tWHERE `tabDocShare`.share_doctype='Event'\n\t\t\t\t\t\tAND `tabDocShare`.share_name=`tabEvent`.name\n\t\t\t\t\t\tAND `tabDocShare`.user=%(user)s\n\t\t\t\t)\n\t\t\t)\n\t\tAND `tabEvent`.status='Open'\n\t\tORDER BY `tabEvent`.starts_on"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_5a_filter_operators_are_stocks() {
        assert_eq!(
            FILTER_OPERATORS,
            [
                "=", ">", "<", ">=", "<=", "!=", "like", "not like", "in", "not in", "between",
                "is"
            ]
        );
    }

    #[test]
    fn bot03_5a_disallowed_params_are_stocks() {
        assert_eq!(
            DISALLOWED_PARAMS,
            [
                "cmd",
                "data",
                "ignore_permissions",
                "view",
                "user",
                "csrf_token",
                "join"
            ]
        );
    }

    #[test]
    fn bot03_5a_page_length_for_link_validation_is_stocks() {
        assert_eq!(PAGE_LENGTH_FOR_LINK_VALIDATION, 25_000);
    }

    #[test]
    fn bot03_5a_user_permission_lists_are_stocks() {
        assert_eq!(LISTS.len(), 17);
        assert!(LISTS.contains(&"can_read"));
        assert!(LISTS.contains(&"in_create"));
        assert_eq!(WEEKDAYS[0], "monday");
        assert_eq!(WEEKDAYS[6], "sunday");
    }

    #[test]
    fn bot03_5a_event_statement_is_stocks() {
        // frappe:frappe/desk/doctype/event/event.py:370-432: the text stock sends.
        let sql = events_sql("`tabEvent`", "", false);
        assert!(sql.starts_with("\n\t\tSELECT `tabEvent`.name,\n"));
        assert!(sql.contains("\t\tFROM `tabEvent`\n\t\tWHERE (\n"));
        assert!(sql.contains("\n\t\t\n\t\t\n\t\tAND (\n"));
        assert!(sql.ends_with("AND `tabEvent`.status='Open'\n\t\tORDER BY `tabEvent`.starts_on"));
        let reminder = events_sql("`tabEvent`", " and x", true);
        assert!(reminder.contains("\n\t\tAND `tabEvent`.send_reminder = 1\n\t\t and x\n"));
    }
}
