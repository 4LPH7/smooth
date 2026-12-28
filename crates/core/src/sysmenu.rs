//! Pure island-aware placement for Windows system tools (`Win+X` / bar context menus).
//!
//! Tools move onto matching taskbar islands when present so Start stays short;
//! missing islands fall back to Start so no tool is ever unreachable.
use crate::config::Island;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    InstalledApps,
    MobilityCenter,
    PowerSettings,
    EventViewer,
    System,
    DeviceManager,
    NetworkSettings,
    DiskManagement,
    ComputerManagement,
    ControlPanel,
    Terminal,
    TerminalAdmin,
    TaskManager,
    WindowsSettings,
    FileExplorer,
    Search,
    Run,
    Power,
    ShowDesktop,
}

/// All Windows system tools in canonical Win+X order (`MobilityCenter` on laptops only).
pub fn all_tools(has_battery: bool) -> Vec<Tool> {
    let mut v = vec![Tool::InstalledApps];
    if has_battery {
        v.push(Tool::MobilityCenter);
    }
    v.extend([
        Tool::PowerSettings,
        Tool::EventViewer,
        Tool::System,
        Tool::DeviceManager,
        Tool::NetworkSettings,
        Tool::DiskManagement,
        Tool::ComputerManagement,
        Tool::ControlPanel,
        Tool::Terminal,
        Tool::TerminalAdmin,
        Tool::TaskManager,
        Tool::WindowsSettings,
        Tool::FileExplorer,
        Tool::Search,
        Tool::Run,
        Tool::Power,
        Tool::ShowDesktop,
    ]);
    v
}

/// Returns the island that owns `tool` given the islands configured on the bar,
/// or `None` when the tool stays in Start's compact system menu.
pub fn owner(tool: Tool, on_bar: &[Island], has_battery: bool) -> Option<Island> {
    let has = |i: Island| on_bar.contains(&i);
    match tool {
        Tool::MobilityCenter if !has_battery => None,
        Tool::MobilityCenter | Tool::PowerSettings => has(Island::Status).then_some(Island::Status),
        Tool::NetworkSettings => has(Island::Network).then_some(Island::Network).or_else(|| has(Island::Status).then_some(Island::Status)),
        Tool::DiskManagement => has(Island::Disk).then_some(Island::Disk),
        Tool::DeviceManager | Tool::EventViewer | Tool::ComputerManagement | Tool::TaskManager => has(Island::Cpu).then_some(Island::Cpu).or_else(|| has(Island::Memory).then_some(Island::Memory)),
        Tool::ShowDesktop => has(Island::ShowDesktop).then_some(Island::ShowDesktop),
        _ => None,
    }
}

/// Tools shown in Start's right-click / `Win+X` menu, plus whether any were moved to bar islands.
pub fn start_tools(on_bar: &[Island], has_battery: bool) -> (Vec<Tool>, bool) {
    let mut kept = vec![];
    let mut moved = false;
    for tool in all_tools(has_battery) {
        if owner(tool, on_bar, has_battery).is_some() {
            moved = true;
        } else {
            kept.push(tool);
        }
    }
    (kept, moved)
}

/// Tools moved onto other taskbar islands (shown in Start's `System tools` submenu without duplicating Start).
pub fn other_tools(on_bar: &[Island], has_battery: bool) -> Vec<Tool> {
    all_tools(has_battery).into_iter().filter(|&t| owner(t, on_bar, has_battery).is_some()).collect()
}

/// Subtle right-aligned shortcut / access-key hint for `Menu::System` rows.
pub fn shortcut(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::InstalledApps => Some("F"),
        Tool::MobilityCenter => Some("B"),
        Tool::PowerSettings => Some("O"),
        Tool::EventViewer => Some("V"),
        Tool::System => Some("Y"),
        Tool::DeviceManager => Some("M"),
        Tool::NetworkSettings => Some("W"),
        Tool::DiskManagement => Some("K"),
        Tool::ComputerManagement => Some("G"),
        Tool::ControlPanel => Some("C"),
        Tool::Terminal => Some("I"),
        Tool::TerminalAdmin => Some("A"),
        Tool::TaskManager => Some("Ctrl+Shift+Esc"),
        Tool::WindowsSettings => Some("Win+I"),
        Tool::FileExplorer => Some("Win+E"),
        Tool::Search => Some("Win+S"),
        Tool::Run => Some("Win+R"),
        Tool::Power => Some("U"),
        Tool::ShowDesktop => Some("Win+D"),
    }
}

/// Windows 11 `Win+X` access key → `Tool` (case-insensitive ASCII letter).
pub fn tool_for_key(key: char) -> Option<Tool> {
    match key.to_ascii_uppercase() {
        'F' => Some(Tool::InstalledApps),
        'B' => Some(Tool::MobilityCenter),
        'O' => Some(Tool::PowerSettings),
        'V' => Some(Tool::EventViewer),
        'Y' => Some(Tool::System),
        'M' => Some(Tool::DeviceManager),
        'W' => Some(Tool::NetworkSettings),
        'K' => Some(Tool::DiskManagement),
        'G' => Some(Tool::ComputerManagement),
        'C' => Some(Tool::ControlPanel),
        'I' => Some(Tool::Terminal),
        'A' => Some(Tool::TerminalAdmin),
        'T' => Some(Tool::TaskManager),
        'N' => Some(Tool::WindowsSettings),
        'E' => Some(Tool::FileExplorer),
        'S' => Some(Tool::Search),
        'R' => Some(Tool::Run),
        'U' => Some(Tool::Power),
        'D' => Some(Tool::ShowDesktop),
        _ => None,
    }
}

/// Power submenu actions matching Windows 11 `Win+X, U, <key>` muscle memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerKey {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// Windows `Win+X, U, <key>` lookup (`U` = Shut down, `R` = Restart, `S` = Sleep, `I` = Sign out, `L` = Lock).
pub fn power_for_key(key: char) -> Option<PowerKey> {
    match key.to_ascii_uppercase() {
        'L' => Some(PowerKey::Lock),
        'S' => Some(PowerKey::Sleep),
        'I' => Some(PowerKey::SignOut),
        'R' => Some(PowerKey::Restart),
        'U' => Some(PowerKey::ShutDown),
        _ => None,
    }
}

/// Contextual system tools shown at the top of a specific taskbar island's right-click menu.
pub fn island_tools(island: Island, on_bar: &[Island], has_battery: bool) -> Vec<Tool> {
    let owned: Vec<Tool> = all_tools(has_battery).into_iter().filter(|&t| owner(t, on_bar, has_battery) == Some(island)).collect();
    if island == Island::Memory && !owned.contains(&Tool::TaskManager) {
        // Memory also offers a direct Task Manager shortcut even when CPU owns the full hardware group.
        return vec![Tool::TaskManager];
    }
    owned
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn minimal_bar_keeps_every_tool_in_start() {
        for has_battery in [false, true] {
            let bar = [Island::Apps, Island::Pill];
            let (kept, moved) = start_tools(&bar, has_battery);
            assert!(!moved);
            assert_eq!(kept, all_tools(has_battery));
        }
    }

    #[test]
    fn full_bar_shortens_start_and_distributes_by_island() {
        let bar = [Island::Apps, Island::Pill, Island::Cpu, Island::Memory, Island::Disk, Island::Network, Island::Status, Island::ShowDesktop];
        let (kept, moved) = start_tools(&bar, true);
        assert!(moved);
        assert_eq!(kept.len(), 10);
        assert!(!kept.contains(&Tool::DiskManagement));
        assert!(!kept.contains(&Tool::NetworkSettings));
        assert!(!kept.contains(&Tool::DeviceManager));
        assert!(!kept.contains(&Tool::ShowDesktop));
        assert_eq!(island_tools(Island::Cpu, &bar, true), vec![Tool::EventViewer, Tool::DeviceManager, Tool::ComputerManagement, Tool::TaskManager]);
        assert_eq!(island_tools(Island::Memory, &bar, true), vec![Tool::TaskManager]);
        assert_eq!(island_tools(Island::Disk, &bar, true), vec![Tool::DiskManagement]);
        assert_eq!(island_tools(Island::Network, &bar, true), vec![Tool::NetworkSettings]);
        assert_eq!(island_tools(Island::Status, &bar, true), vec![Tool::MobilityCenter, Tool::PowerSettings]);
        assert_eq!(island_tools(Island::ShowDesktop, &bar, true), vec![Tool::ShowDesktop]);
    }

    #[test]
    fn other_tools_complements_start_without_overlap() {
        let bar = [Island::Apps, Island::Pill, Island::Cpu, Island::Memory, Island::Status];
        for has_battery in [false, true] {
            let start: HashSet<Tool> = start_tools(&bar, has_battery).0.into_iter().collect();
            let other: HashSet<Tool> = other_tools(&bar, has_battery).into_iter().collect();
            let all: HashSet<Tool> = all_tools(has_battery).into_iter().collect();
            assert!(start.is_disjoint(&other));
            assert_eq!(&start | &other, all);
        }
    }

    #[test]
    fn mnemonics_match_windows_power_user_keys() {
        // Win+X, U, U => Shut down; U, R => Restart; U, S => Sleep; U, I => Sign out; U, L => Lock.
        assert_eq!(tool_for_key('u'), Some(Tool::Power));
        assert_eq!(power_for_key('u'), Some(PowerKey::ShutDown));
        assert_eq!(power_for_key('R'), Some(PowerKey::Restart));
        assert_eq!(power_for_key('s'), Some(PowerKey::Sleep));
        assert_eq!(power_for_key('i'), Some(PowerKey::SignOut));
        assert_eq!(power_for_key('l'), Some(PowerKey::Lock));
        assert_eq!(power_for_key('z'), None);
        // Core Win+X keys remain unique across every tool.
        let mut seen = HashSet::new();
        for ch in 'A'..='Z' {
            if let Some(t) = tool_for_key(ch) {
                assert!(seen.insert(t), "duplicate mnemonic for {t:?} at {ch}");
            }
        }
        assert_eq!(seen.len(), all_tools(true).len());
    }

    #[test]
    fn union_of_start_and_islands_never_loses_a_tool() {
        let bars: &[&[Island]] = &[
            &[Island::Apps, Island::Pill],
            &[Island::Apps, Island::Pill, Island::Status],
            &[Island::Apps, Island::Pill, Island::Memory],
            &[Island::Apps, Island::Pill, Island::Network],
            &[Island::Apps, Island::Pill, Island::Disk, Island::ShowDesktop],
            &[Island::Apps, Island::Pill, Island::Cpu, Island::Memory, Island::Disk, Island::Network, Island::Status, Island::ShowDesktop],
        ];
        for bar in bars {
            for has_battery in [false, true] {
                let expected: HashSet<Tool> = all_tools(has_battery).into_iter().collect();
                let mut seen: HashSet<Tool> = start_tools(bar, has_battery).0.into_iter().collect();
                for &i in *bar {
                    seen.extend(island_tools(i, bar, has_battery));
                }
                assert_eq!(seen, expected, "bar={bar:?} has_battery={has_battery}");
            }
        }
    }
}
