use std::fs;
use anyhow::{Result, ensure};
use fern_core::{Id, Store, sync::Change};

fn ids() -> Result<(Id, Id)> {
    let file = fs::read_to_string("ids")?;
    let (first, second) = file.split_once('\n').unwrap();
    Ok((first.parse()?, second.parse()?))
}

fn send(store: &Store) -> Result<()> {
    let changes = store.changes_since(0)?.0;
    let json = serde_json::to_string(&changes.iter().map(Change::to_json).collect::<Vec<_>>())?;
    ensure!(!json.contains("project_tabs"), "device-local settings on the wire");
    fs::write("exchange.json", json)?;
    Ok(())
}

fn receive(store: &Store) -> Result<()> {
    let changes: Vec<serde_json::Value> = serde_json::from_slice(&fs::read("exchange.json")?)?;
    let wire = changes.iter().map(Change::from_json).collect::<Result<Vec<_>>>()?;
    store.apply_changes(&wire)?;
    Ok(())
}
