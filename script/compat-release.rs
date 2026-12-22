
fn main() -> Result<()> {
    let mode = std::env::args().nth(1).unwrap();
    match &*mode {
        "create" => {
            let db = Store::open("profile-a.db")?;
            let first = db.create_list("Initial")?.id;
            let second = db.create_list("Nested")?.id;
            db.set_list_parent(second, Some(first))?;
            db.set_setting(&format!("kanban:list:{first}"), "1")?;
            db.set_setting("locale", "de")?;
            db.save_filter(&fern_core::SmartFilter { name: "Initial view".into(), ..Default::default() })?;
            fs::write("ids", format!("{first}\n{second}"))?;
        }
        "receive" | "restore" => {
            let db = Store::open("profile-b.db")?;
            let (first, second) = ids()?;
            receive(&db)?;
            ensure!(db.setting("project_tabs:pins:v1")?.is_none());
            ensure!(db.setting("project_tabs:recent:v1")?.is_none());
            ensure!(db.setting("project_tabs:open:v1")?.is_none());
            ensure!(db.setting("project_tabs:session:v1")?.is_none());
            ensure!(db.setting("project_tabs:smart:v1")?.is_none());
            ensure!(db.setting("appearance.project_tabs")?.is_none());
            let lists = db.lists()?;
            ensure!(lists.iter().any(|l| l.id == second && l.parent_id == Some(first) && l.name == "From preview"));
            if mode == "receive" {
                let mut view = db.filters()?.into_iter().find(|f| f.name == "Initial view").unwrap();
                view.name = "Renamed remotely".into();
                db.save_filter(&view)?;
                db.rename_list(first, "From public release")?;
                db.set_list_color(first, Some("#3355AA"))?;
                db.set_list_archived(first, true)?;
            } else {
                ensure!(lists.iter().any(|l| l.id == first && l.name == "From public release" && l.archived));
                db.set_list_archived(first, false)?;
            }
            send(&db)?;
        }
        "rollback" => {
            // A normal v0.4.3 edit on a profile that the preview has already used.
            let db = Store::open("profile-a.db")?;
            let (first, second) = ids()?;
            ensure!(db.setting("project_tabs:pins:v1")? == Some(second.to_string()));
            ensure!(db.setting("project_tabs:recent:v1")? == Some(first.to_string()));
            ensure!(db.setting("project_tabs:open:v1")? == Some(first.to_string()));
            ensure!(db.setting("locale")?.as_deref() == Some("de"));
            ensure!(db.setting("project_tabs:smart:v1")?.as_deref() == Some("inbox\ntoday\nall\ntomorrow\nweek"));
            let state: serde_json::Value = serde_json::from_str(&db.setting("project_tabs:session:v1")?.unwrap())?;
            let filter = db.filters()?.into_iter().find(|f| f.name == "Renamed remotely").unwrap();
            ensure!(state["section"] == format!("filter:{}", filter.id) && state["active"] == format!("list:{first}"));
            ensure!(db.setting(&format!("kanban:list:{first}"))?.as_deref() == Some("1"));
            ensure!(db.setting("appearance.project_tabs")?.as_deref() == Some("never"));
            db.update_preferences(|p| p.hour12 = true)?;
            ensure!(db.setting("appearance.project_tabs")?.as_deref() == Some("never"));
            db.rename_list(second, "After rollback")?;
            db.set_setting("locale", "ru")?;
            send(&db)?;
        }
        _ => unreachable!(),
    }
    println!("v0.4.3 {mode}: OK");
    Ok(())
}
