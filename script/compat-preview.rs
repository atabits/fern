
#[path = "../../task_ui/src/project_tabs.rs"]
mod project_tabs;

fn main() -> Result<()> {
    let mode = std::env::args().nth(1).unwrap();
    let db = Store::open("profile-a.db")?;
    let (first, second) = ids()?;
    let mut tabs = project_tabs::ProjectTabs::load(&db)?;
    let visible = |tabs: &project_tabs::ProjectTabs| -> Result<_> {
        let lists = db.lists()?;
        let archived = fern_core::ListTree::build(&lists).effectively_archived_ids();
        Ok(tabs.visible(&lists, &archived))
    };
    let strip = |tabs: &project_tabs::ProjectTabs| -> Result<_> {
        let lists = db.lists()?;
        let archived = fern_core::ListTree::build(&lists).effectively_archived_ids();
        Ok(tabs.strip(&lists, &archived))
    };
    match &*mode {
        "upgrade" => {
            ensure!(visible(&tabs)? == (vec![], vec![]));
            let cursor = db.changes_since(0)?.1;
            ensure!(db.preferences()?.tab_bar == fern_core::TabBarMode::Automatic);
            db.update_preferences(|p| p.tab_bar = fern_core::TabBarMode::Never)?;
            ensure!(db.changes_since(cursor)?.0.is_empty());
            tabs.toggle_pin(&db, second)?;
            tabs.preview(&db, first)?;
            ensure!(tabs.preview_id() == Some(first));
            tabs.visit(&db, first)?;
            ensure!(tabs.preview_id().is_none());
            let filter = db.filters()?.into_iter().find(|f| f.name == "Initial view").unwrap();
            db.set_setting("project_tabs:smart:v1", "inbox\ntoday\nall\ntomorrow\nweek")?;
            let session = serde_json::json!({"active":format!("list:{first}"),"sidebar":false,"section":format!("filter:{}", filter.id)});
            db.set_setting("project_tabs:session:v1", &session.to_string())?;
            ensure!(tabs.close_many(&db, &[first, second])? == 1);
            tabs.undo_close_many(&db, &std::collections::HashSet::from([first, second]))?;
            ensure!(!tabs.close(&db, second)?);
            ensure!(tabs.close(&db, first)?);
            ensure!(strip(&tabs)? == (vec![second], vec![first]));
            tabs.visit(&db, first)?;
            ensure!(strip(&tabs)? == (vec![second, first], vec![]));
            ensure!(db.changes_since(cursor)?.0.is_empty());
            ensure!(visible(&tabs)? == (vec![second], vec![first]));
            ensure!(strip(&tabs)? == (vec![second, first], vec![]));
            db.rename_list(second, "From preview")?;
            send(&db)?;
        }
        "pull" => {
            receive(&db)?;
            let renamed = db.filters()?.into_iter().find(|f| f.name == "Renamed remotely").unwrap();
            let state: serde_json::Value = serde_json::from_str(&db.setting("project_tabs:session:v1")?.unwrap())?;
            ensure!(state["section"] == format!("filter:{}", renamed.id));
            ensure!(!state.to_string().contains("Initial view"));
            ensure!(db.lists()?.iter().any(|l| l.id == first && l.name == "From public release" && l.archived
                && l.color.as_deref() == Some("#3355AA")));
            ensure!(visible(&tabs)? == (vec![], vec![]));
            ensure!(strip(&tabs)? == (vec![], vec![]));
            send(&db)?;
        }
        "unarchive" => {
            receive(&db)?;
            ensure!(visible(&tabs)? == (vec![second], vec![first]));
            ensure!(strip(&tabs)? == (vec![second, first], vec![]));
        }
        "reopen" => {
            ensure!(visible(&tabs)? == (vec![second], vec![first]));
            ensure!(strip(&tabs)? == (vec![second, first], vec![]));
            ensure!(db.lists()?.iter().any(|l| l.id == second && l.name == "After rollback"));
            ensure!(db.setting("locale")?.as_deref() == Some("ru"));
            ensure!(db.preferences()?.tab_bar == fern_core::TabBarMode::Never);
            ensure!(db.preferences()?.hour12);
            ensure!(db.setting("project_tabs:smart:v1")?.as_deref() == Some("inbox\ntoday\nall\ntomorrow\nweek"));
            let state: serde_json::Value = serde_json::from_str(&db.setting("project_tabs:session:v1")?.unwrap())?;
            let filter = db.filters()?.into_iter().find(|f| f.name == "Renamed remotely").unwrap();
            ensure!(state["section"] == format!("filter:{}", filter.id) && state["active"] == format!("list:{first}"));
        }
        _ => unreachable!(),
    }
    println!("project tabs {mode}: OK");
    Ok(())
}
