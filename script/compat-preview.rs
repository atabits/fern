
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
    match &*mode {
        "upgrade" => {
            ensure!(visible(&tabs)? == (vec![], vec![]));
            let cursor = db.changes_since(0)?.1;
            tabs.toggle_pin(&db, second)?;
            tabs.visit(&db, first)?;
            ensure!(db.changes_since(cursor)?.0.is_empty());
            ensure!(visible(&tabs)? == (vec![second], vec![first]));
            db.rename_list(second, "From preview")?;
            send(&db)?;
        }
        "pull" => {
            receive(&db)?;
            ensure!(db.lists()?.iter().any(|l| l.id == first && l.name == "From public release" && l.archived
                && l.color.as_deref() == Some("#3355AA")));
            ensure!(visible(&tabs)? == (vec![], vec![]));
            send(&db)?;
        }
        "unarchive" => {
            receive(&db)?;
            ensure!(visible(&tabs)? == (vec![second], vec![first]));
        }
        "reopen" => {
            ensure!(visible(&tabs)? == (vec![second], vec![first]));
            ensure!(db.lists()?.iter().any(|l| l.id == second && l.name == "After rollback"));
            ensure!(db.setting("locale")?.as_deref() == Some("ru"));
        }
        _ => unreachable!(),
    }
    println!("project tabs {mode}: OK");
    Ok(())
}
