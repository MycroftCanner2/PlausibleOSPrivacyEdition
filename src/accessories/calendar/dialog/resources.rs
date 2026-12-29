//! CALENDAR/MESSAGES/USA/CALENDAR.DLG. Converted resource positions and
//! captions, preserving dialog units and resource/tab order. IDCN_TODATE
//! is the only edit in IDD_DATE and the second edit in IDD_REMOVE.
use super::super::file::*;
use super::{Control::*, DialogKind, Form, Item};

pub(super) fn form(kind: DialogKind) -> &'static Form {
    match kind {
        DialogKind::Remove => &Form {
            title: "Remove",
            units: [20, 20, 124, 60],
            items: &[
                Item(Label, "Remove Appointments:", [4, 8, 88, 10]),
                Item(Label, "&From:", [4, 26, 20, 10]),
                Item(Edit(0), "", [28, 24, 46, 12]),
                Item(Label, "&To:", [4, 42, 12, 10]),
                Item(Edit(1), "", [28, 40, 46, 12]),
                Item(Accept, "OK", [84, 23, 35, 14]),
                Item(Cancel, "Cancel", [84, 39, 35, 14]),
            ],
        },
        DialogKind::Date => &Form {
            title: "Show Date",
            units: [20, 20, 144, 44],
            items: &[
                Item(Label, "&Show Date:", [4, 10, 43, 10]),
                Item(Edit(0), "", [51, 10, 46, 12]),
                Item(Accept, "OK", [104, 7, 35, 14]),
                Item(Cancel, "Cancel", [104, 24, 35, 14]),
            ],
        },
        DialogKind::Alarm => &Form {
            title: "Alarm Controls",
            units: [20, 36, 154, 40],
            items: &[
                Item(Label, "&Early Ring (0 - 10):", [4, 8, 80, 10]),
                Item(Edit(0), "", [79, 7, 16, 12]),
                Item(Sound, "&Sound", [4, 22, 39, 12]),
                Item(Accept, "OK", [114, 5, 35, 14]),
                Item(Cancel, "Cancel", [114, 21, 35, 14]),
            ],
        },
        DialogKind::Special => &Form {
            title: "Special Time",
            units: [20, 20, 170, 44],
            items: &[
                Item(Label, "&Special Time:", [4, 8, 52, 10]),
                Item(Edit(0), "", [55, 7, 35, 12]),
                Item(AmPm(false), "&AM", [100, 7, 30, 12]),
                Item(AmPm(true), "&PM", [135, 7, 30, 12]),
                Item(Insert, "&Insert", [21, 25, 35, 16]),
                Item(Delete, "&Delete", [69, 24, 35, 16]),
                Item(Cancel, "Cancel", [115, 24, 35, 16]),
            ],
        },
        DialogKind::Settings => &Form {
            title: "Day Settings",
            units: [26, 36, 164, 57],
            items: &[
                Item(Label, "&Interval:", [4, 9, 45, 10]),
                Item(Interval(15), "15", [56, 7, 24, 12]),
                Item(Interval(30), "30", [80, 7, 23, 12]),
                Item(Interval(60), "60", [104, 7, 24, 12]),
                Item(Label, "&Hour Format:", [4, 25, 48, 10]),
                Item(Hour(false), "12", [56, 23, 23, 12]),
                Item(Hour(true), "24", [80, 23, 25, 12]),
                Item(Label, "&Starting Time:", [4, 41, 56, 10]),
                Item(Edit(0), "", [64, 40, 40, 12]),
                Item(Accept, "OK", [124, 25, 35, 14]),
                Item(Cancel, "Cancel", [124, 41, 35, 14]),
            ],
        },
        DialogKind::Mark => &Form {
            title: "Day Markings",
            units: [9, 41, 130, 96],
            items: &[
                Item(Label, "Mark Symbol", [4, 4, 48, 10]),
                Item(Mark(MARK_BOX), "Symbol &1 - []", [15, 16, 70, 12]),
                Item(Mark(MARK_PARENS), "Symbol &2 - ( )", [15, 30, 70, 12]),
                Item(Mark(MARK_CIRCLE), "Symbol &3 - o", [15, 46, 70, 12]),
                Item(Mark(MARK_CROSS), "Symbol &4 - x", [15, 61, 70, 12]),
                Item(Mark(MARK_UNDER), "Symbol &5 - _", [15, 76, 70, 12]),
                Item(Accept, "OK", [90, 26, 35, 14]),
                Item(Cancel, "Cancel", [90, 46, 35, 14]),
            ],
        },
    }
}
