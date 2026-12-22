// Sample profile for the standalone review app only. The product branch has no demo logic.
fn preview_projects(store: &Store) -> Result<fern_core::Id> {
    let today = chrono::Local::now().date_naive();
    store.set_setting("locale", "ru")?;
    store.set_setting("last_started_version", env!("CARGO_PKG_VERSION"))?;
    store.set_setting("theme", "system")?;
    store.set_setting("theme.light", "teal")?;
    store.set_setting("theme.dark", "darkgreen")?;
    store.set_setting("kanban:column_size", "m")?;
    store.set_setting("plugins_safe_mode", "1")?;
    let mut tabs = task_ui::project_tabs::ProjectTabs::load(store)?;
    let mut ids = Vec::new();
    for (index, (name, color)) in [
        ("Работа", "#9B88E8"), ("Личное", "#E79D58"), ("Fern", "#37BB95"),
        ("Лиссабон", "#5C9BE8"), ("Книги", "#DC81A3"), ("Маркетинг", "#DB8DFA"),
        ("Ремонт", "#FE9160"), ("Фотография", "#74D5DE"),
    ].into_iter().enumerate() {
        let id = store.create_list(name)?.id;
        store.set_list_color(id, Some(color))?;
        if index == 2 {
            tabs.toggle_pin(store, id)?;
        }
        if !matches!(index, 1 | 4 | 7) {
            store.set_setting(&format!("kanban:list:{id}"), "1")?;
            store.set_setting(&format!("kanban_workflow:list:{id}"), "1")?;
            store.set_setting(&format!("kanban:hide_new_section:list:{id}"), "1")?;
        }
        ids.push(id);
    }
    for index in [0, 1, 3, 0] {
        tabs.visit(store, ids[index])?;
    }
    for (name, color) in [
        ("дизайн", "#D26995"), ("финансы", "#D49B49"), ("встреча", "#6B87DE"),
        ("редактура", "#AB7AE8"), ("исследование", "#8188C9"),
    ] {
        store.add_tag(name, Some(color), None)?;
    }
    // (title, state, optional tag, optional date offset). Use the same Store mutations
    // as ordinary edits so the sample also exercises real progress and open counts.
    let boards: &[&[(&str, u8, &str, Option<i64>)]] = &[
        &[
            ("Собрать референсы для лендинга", 0, "дизайн", Some(0)),
            ("Согласовать бюджет на январь", 0, "финансы", Some(1)),
            ("Подготовить вопросы для интервью", 0, "", Some(3)),
            ("Обновить план запуска", 0, "", None),
            ("Прототип личного кабинета", 1, "дизайн", Some(0)),
            ("Встреча с командой", 1, "встреча", Some(1)),
            ("Написать текст для рассылки", 1, "редактура", None),
            ("Собрать обратную связь", 2, "исследование", Some(-1)),
            ("Отправить договор", 2, "", None),
        ],
        &[("Выбрать маршрут на выходные", 0, "", Some(1)), ("Купить билеты в театр", 0, "", None),
          ("Отнести велосипед в мастерскую", 0, "", None), ("Позвонить родителям", 0, "", Some(0)),
          ("Забронировать столик", 2, "", None)],
        &[("Проверить раскладку вкладок", 0, "дизайн", None), ("Проверить синхронизацию", 1, "", Some(1)),
          ("Подготовить заметки к версии", 0, "редактура", None), ("Сверить переводы", 1, "", None),
          ("Разобрать отзывы", 2, "", None)],
        &[("Проверить билеты", 0, "", None), ("Выбрать квартиру", 1, "", None),
          ("Сохранить карту города", 0, "", None), ("Составить маршрут", 2, "", None)],
        &[("Невидимые города", 0, "", None), ("Дизайн привычных вещей", 0, "", None), ("Человек в поисках смысла", 2, "", None)],
        &[("Сверстать письмо", 0, "дизайн", None), ("Проверить аудиторию", 1, "", None)],
        &[("Заказать краску", 0, "", None), ("Выбрать светильник", 1, "", None)],
        &[("Проявить плёнку", 0, "", None), ("Разобрать архив", 0, "", None)],
    ];
    for (index, board) in boards.iter().enumerate() {
        for &(title, state, tag, offset) in *board {
            let task = store.add_task_at(title, false)?;
            store.set_list(task.id, Some(ids[index]))?;
            if let Some(days) = offset {
                let time = match title {
                    "Прототип личного кабинета" => chrono::NaiveTime::from_hms_opt(15, 0, 0),
                    "Встреча с командой" => chrono::NaiveTime::from_hms_opt(11, 0, 0),
                    _ => None,
                };
                store.set_due(task.id, Some(today + chrono::Duration::days(days)), time)?;
            }
            if !tag.is_empty() {
                store.set_task_tag(task.id, tag, true)?;
            }
            match state {
                1 => store.set_in_progress(task.id, true)?,
                2 => store.set_completed(task.id, true)?,
                _ => {}
            }
        }
    }
    let mut filter = fern_core::SmartFilter { name: "К запуску".into(), ..Default::default() };
    filter.rules.advanced = true;
    filter.rules.conditions = vec![fern_core::Condition::new(fern_core::ConditionValue::Include("запуск".into()))];
    store.save_filter(&filter)?;
    // A pair of same-name subprojects makes the short labels testable.
    for parent in [ids[4], ids[7]] {
        let child = store.create_list("Идеи")?.id;
        store.set_list_parent(child, Some(parent))?;
    }
    // After the initial seed use the real product restore and quit paths unchanged.
    store.set_setting("project_tabs:smart:v1", "inbox\ntoday")?;
    let session = serde_json::json!({"active":format!("list:{}", ids[0]),"sidebar":false});
    store.set_setting("project_tabs:session:v1", &session.to_string())?;
    store.set_setting("demo_start_project", &ids[0].to_string())?;
    Ok(ids[0])
}
