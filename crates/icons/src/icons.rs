//! Names of the icons in `assets/icons`. Each variant maps to `icons/<snake_case_name>.svg`.

use std::sync::Arc;

use strum::{EnumIter, IntoStaticStr};

#[derive(Debug, PartialEq, Eq, Hash, Copy, Clone, EnumIter, IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum IconName {
    AlarmClock,
    Archive,
    ArchiveRestore,
    ArrowDown,
    ArrowDownUp,
    ArrowUp,
    Ban,
    Baseline,
    Bell,
    BetweenVerticalEnd,
    BetweenVerticalStart,
    Bold,
    Bookmark,
    BrushCleaning,
    Cake,
    CalendarCheck,
    CalendarDays,
    CalendarHeart,
    CalendarPlus,
    CalendarRange,
    CalendarX,
    ChartGantt,
    ChartNoAxesColumn,
    ChartPie,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronsUpDown,
    Circle,
    CircleAlert,
    CircleCheck,
    CircleDot,
    CircleQuestionMark,
    Clock,
    Code,
    Copy,
    CornerDownRight,
    Ellipsis,
    Eye,
    EyeOff,
    FernCalendar,
    FernCountdown,
    FernFocus,
    FernHabit,
    FernHorizons,
    FernLifeClock,
    FernMatrix,
    FernTasks,
    FileText,
    Flag,
    FlagFilled,
    Flame,
    Folder,
    FolderOpen,
    Funnel,
    Gift,
    Heading,
    Heart,
    Highlighter,
    History,
    Hourglass,
    Image,
    Inbox,
    Info,
    Italic,
    Kanban,
    Keyboard,
    Languages,
    Layers,
    LayoutGrid,
    LayoutTemplate,
    Lightbulb,
    Link,
    List,
    ListChecks,
    ListOrdered,
    ListTree,
    Mail,
    Map,
    MapPin,
    Menu,
    MessageSquareText,
    Minus,
    Moon,
    PaintRoller,
    PanelBottom,
    PanelLeft,
    Paperclip,
    Pause,
    PictureInPicture2,
    Pencil,
    Percent,
    Pin,
    PinOff,
    Play,
    Plus,
    Printer,
    PriorityHigh,
    PriorityLow,
    PriorityMedium,
    Quote,
    RefreshCw,
    Repeat,
    RotateCcw,
    Rows3,
    Search,
    SeparatorHorizontal,
    Settings,
    Settings2,
    Share,
    Smile,
    Square,
    SquareArrowOutUpRight,
    SquareArrowRight,
    SquareCheck,
    SquareCheckBig,
    SquareX,
    StickyNote,
    Strikethrough,
    Sun,
    Sunrise,
    Tag,
    Target,
    Timer,
    ToggleRight,
    Trash,
    Underline,
    User,
    /// The caption buttons of the app's own title bar on Linux (`title_bar`).
    WindowClose,
    WindowMaximize,
    WindowMinimize,
    WindowRestore,
    X,
    Zap,
}

impl IconName {
    /// The asset path of this icon.
    pub fn path(self) -> Arc<str> {
        let file_stem: &'static str = self.into();
        format!("icons/{file_stem}.svg").into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strum::IntoEnumIterator;

    #[test]
    fn every_icon_has_a_file() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for icon in IconName::iter() {
            assert!(dir.join(&*icon.path()).exists(), "missing file for {icon:?}");
        }
    }
}
