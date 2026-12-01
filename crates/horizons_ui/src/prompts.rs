//! Soft reflection prompts shown in the bottom-right corner of Horizons.

use fern_i18n::Locale;

pub(crate) const PROMPT_COUNT: usize = 20;

const EN_PROMPTS: [&str; PROMPT_COUNT] = [
    "What would you do if you weren't afraid?",
    "What single task today would make this week feel meaningful?",
    "Which commitment can you let go of to make room for what matters?",
    "What will your future self thank you for starting this month?",
    "Where is your attention going that deserves less of it?",
    "What is one bold goal worth placing on your year horizon?",
    "If this week had only three wins, what would they be?",
    "What small habit today compounds into the life you want?",
    "What are you postponing simply because the first step feels unclear?",
    "Who would you love to reconnect with before this month ends?",
    "What would look effortless if you simplified it by half?",
    "Which task on your list brings energy rather than drains it?",
    "What skill would transform your next decade if you practiced it weekly?",
    "What does a calm, well-spent evening look like tonight?",
    "What promise to yourself deserves priority over urgent noise?",
    "If you could finish only one thing before Friday, what is it?",
    "What unfinished project still sparks curiosity in you?",
    "How can you make today's hardest task ten percent lighter?",
    "What milestone this year will you remember five years from now?",
    "What matters enough to carry across seasons, not just days?",
];

const RU_PROMPTS: [&str; PROMPT_COUNT] = [
    "Что бы вы сделали, если бы ничего не боялись?",
    "Какая одна задача сегодня сделает эту неделю по-настоящему значимой?",
    "От какого обязательства можно отказаться, чтобы освободить место главному?",
    "За какое начинание в этом месяце вы поблагодарите себя через год?",
    "Куда сейчас уходит внимание, хотя оно того не стоит?",
    "Какую смелую цель стоит поставить на горизонт этого года?",
    "Если бы на этой неделе было только три победы — какие они?",
    "Какая маленькая привычка сегодня строит жизнь, которой вы хотите жить?",
    "Что вы откладываете лишь потому, что первый шаг кажется неясным?",
    "С кем хочется восстановить тёплую связь до конца этого месяца?",
    "Что стало бы лёгким, если упростить это вдвое?",
    "Какая задача в вашем списке наполняет энергией, а не забирает её?",
    "Какой навык изменит ваше десятилетие, если уделять ему час каждую неделю?",
    "Как выглядит спокойный и наполненный вечер именно сегодня?",
    "Какое обещание себе важнее сегодняшней суеты?",
    "Если до пятницы можно завершить лишь одно дело — что это будет?",
    "Какой незавершённый проект всё ещё вызывает у вас живой интерес?",
    "Как сделать самую сложную задачу дня хотя бы на десять процентов проще?",
    "Какое событие этого года вы будете с теплом вспоминать через пять лет?",
    "Что достаточно важно, чтобы нести это сквозь годы, а не только дни?",
];

const ZH_CN_PROMPTS: [&str; PROMPT_COUNT] = [
    "如果无所畏惧，你会做什么？",
    "今天完成哪一件事，会让这一周变得更有意义？",
    "放下哪项承诺，能为真正重要的事腾出空间？",
    "这个月开始做哪件事，未来的你会感激现在的自己？",
    "你的注意力正流向哪里，其实并不值得那么多投入？",
    "有什么大胆的目标，值得放进今年的视野里？",
    "如果这周只追求三个成果，它们会是什么？",
    "今天哪一个微小的习惯，会复利成你想要的人生？",
    "哪件事你一直在拖延，只是因为第一步还不够清晰？",
    "在这个月结束前，你想重新联系哪位重要的人？",
    "如果把眼前的计划精简一半，什么会变得轻松起来？",
    "清单上的哪件事能带给你能量，而不是消耗你？",
    "如果每周坚持练习一项技能，哪一项会改变你的下一个十年？",
    "一个平静而充实的今晚，对你来说是什么样子？",
    "哪一个对自己的约定，比眼前的琐事更值得优先？",
    "如果周五前只能完成一件事，你会选择哪一件？",
    "哪个尚未完成的项目，至今仍然让你心生好奇？",
    "如何让今天最难的那项任务变得稍微轻松一点？",
    "今年的哪一个里程碑，五年后你依然会清晰记得？",
    "什么事情足够重要，值得跨越季节而非只停留在一天？",
];

const ZH_TW_PROMPTS: [&str; PROMPT_COUNT] = [
    "如果不再害怕，你會想做什麼？",
    "今天完成哪一件事，會讓這一週顯得特別有意義？",
    "放下哪個承諾，能為真正重要的事騰出空間？",
    "這個月開始做哪件事，未來的你會感謝現在的自己？",
    "你的注意力正流向哪裡，其實並不值得那麼多投入？",
    "有什麼大膽的目標，值得放進今年的視野裡？",
    "如果這週只追求三個收穫，它們會是什麼？",
    "今天哪一個微小的習慣，能慢慢累積成你想要的生活？",
    "哪件事你一直拖著，只是因為第一步還不夠清晰？",
    "在這個月結束前，你想重新聯絡哪位重要的人？",
    "如果把眼前的計畫精簡一半，什麼會變得輕鬆許多？",
    "清單上的哪件事能帶給你能量，而不是消耗你？",
    "如果每週練習一項技能，哪一項會改變你的下一個十年？",
    "一個平靜又充實的今晚，對你來說是什麼模樣？",
    "哪一個對自己的約定，比眼前的雜事更值得優先？",
    "如果週五前只能完成一件事，你會選擇哪一件？",
    "哪個還沒完成的專案，至今仍然讓你充滿好奇？",
    "怎麼做能讓今天最困難的任務，稍微輕鬆個百分之十？",
    "今年的哪一個里程碑，五年後你依然會記得？",
    "什麼事情足夠重要，值得跨越季節，而不只停留在這一天？",
];

const DE_PROMPTS: [&str; PROMPT_COUNT] = [
    "Was würdest du tun, wenn du keine Angst hättest?",
    "Welche eine Aufgabe heute würde dieser Woche echten Sinn geben?",
    "Welche Verpflichtung kannst du loslassen, um Raum für das Wesentliche zu schaffen?",
    "Wofür wird dir dein zukünftiges Ich danken, wenn du noch diesen Monat damit beginnst?",
    "Wohin fließt gerade deine Aufmerksamkeit, obwohl es weniger davon verdient?",
    "Welches mutige Ziel verdient einen Platz auf deinem Jahreshorizont?",
    "Wenn diese Woche nur drei Erfolge hätte – welche wären es?",
    "Welche kleine Gewohnheit heute wächst Schritt für Schritt zu dem Leben, das du dir wünschst?",
    "Was schiebst du nur deshalb auf, weil der erste Schritt noch unklar wirkt?",
    "Mit wem möchtest du dich noch vor Monatsende wieder verbinden?",
    "Was würde mühelos wirken, wenn du es um die Hälfte vereinfachst?",
    "Welche Aufgabe auf deiner Liste schenkt dir Energie, statt sie dir zu rauben?",
    "Welche Fähigkeit würde dein nächstes Jahrzehnt verändern, wenn du sie jede Woche übst?",
    "Wie sieht für dich heute ein ruhiger, erfüllter Abend aus?",
    "Welches Versprechen an dich selbst hat Vorrang vor all der dringenden Hektik?",
    "Wenn du bis Freitag nur eine einzige Sache abschließen könntest – welche wäre es?",
    "Welches unvollendete Projekt weckt in dir immer noch Neugier?",
    "Wie kannst du die schwerste Aufgabe des Tages um zehn Prozent leichter machen?",
    "An welchen Meilenstein dieses Jahres wirst du dich noch in fünf Jahren erinnern?",
    "Was ist wichtig genug, um es über Jahreszeiten hinweg zu tragen – nicht nur über Tage?",
];

const ES_PROMPTS: [&str; PROMPT_COUNT] = [
    "¿Qué harías si no tuvieras miedo?",
    "¿Qué única tarea de hoy haría que esta semana tuviera verdadero sentido?",
    "¿Qué compromiso puedes soltar para hacer espacio a lo que de verdad importa?",
    "¿Qué agradecerá tu yo del futuro que hayas empezado este mes?",
    "¿Hacia dónde se está yendo tu atención que merece menos de ella?",
    "¿Qué meta valiente merece un lugar en tu horizonte de este año?",
    "Si esta semana tuviera solo tres logros, ¿cuáles serían?",
    "¿Qué pequeño hábito de hoy se acumula hasta construir la vida que quieres?",
    "¿Qué estás posponiendo solo porque el primer paso todavía parece difuso?",
    "¿Con quién te gustaría volver a conectar antes de que termine el mes?",
    "¿Qué parecería sencillo si lo simplificaras a la mitad?",
    "¿Qué tarea de tu lista te da energía en lugar de quitártela?",
    "¿Qué habilidad transformaría tu próxima década si la practicaras cada semana?",
    "¿Cómo sería una tarde tranquila y bien aprovechada hoy?",
    "¿Qué promesa hecha a ti mismo merece prioridad sobre el ruido urgente?",
    "Si solo pudieras terminar una cosa antes del viernes, ¿cuál sería?",
    "¿Qué proyecto inacabado sigue despertando tu curiosidad?",
    "¿Cómo puedes hacer que la tarea más difícil de hoy sea un diez por ciento más ligera?",
    "¿Qué hito de este año recordarás dentro de cinco años?",
    "¿Qué importa lo suficiente como para acompañarte a lo largo de las estaciones, y no solo unos días?",
];

const FR_PROMPTS: [&str; PROMPT_COUNT] = [
    "Que ferais-tu si tu n'avais pas peur ?",
    "Quelle unique tâche aujourd'hui donnerait tout son sens à cette semaine ?",
    "De quel engagement peux-tu te libérer pour faire place à l'essentiel ?",
    "De quoi ton toi du futur te remerciera-t-il d'avoir commencé ce mois-ci ?",
    "Où part ton attention alors que cela en mérite moins ?",
    "Quel objectif audacieux mérite sa place sur ton horizon de l'année ?",
    "Si cette semaine ne comptait que trois victoires, quelles seraient-elles ?",
    "Quelle petite habitude d'aujourd'hui construit peu à peu la vie que tu souhaites ?",
    "Que remets-tu à plus tard simplement parce que le premier pas reste flou ?",
    "Avec qui aimerais-tu reprendre contact avant la fin du mois ?",
    "Qu'est-ce qui deviendrait fluide si tu le simplifiais de moitié ?",
    "Quelle tâche de ta liste te donne de l'énergie au lieu de t'en prendre ?",
    "Quelle compétence transformerait ta prochaine décennie si tu la pratiquais chaque semaine ?",
    "À quoi ressemble une soirée calme et pleinement vécue ce soir ?",
    "Quelle promesse envers toi-même mérite la priorité sur le bruit des urgences ?",
    "Si tu ne pouvais terminer qu'une seule chose avant vendredi, laquelle serait-ce ?",
    "Quel projet inachevé éveille encore ta curiosité ?",
    "Comment rendre la tâche la plus difficile d'aujourd'hui dix pour cent plus légère ?",
    "De quel jalon de cette année te souviendras-tu encore dans cinq ans ?",
    "Qu'est-ce qui compte assez pour traverser les saisons, et pas seulement les jours ?",
];

const PT_BR_PROMPTS: [&str; PROMPT_COUNT] = [
    "O que você faria se não tivesse medo?",
    "Qual única tarefa hoje faria esta semana parecer realmente significativa?",
    "De qual compromisso você pode abrir mão para dar espaço ao que importa?",
    "Pelo que o seu eu do futuro vai te agradecer por ter começado este mês?",
    "Para onde está indo a sua atenção que merece menos dela?",
    "Qual meta ousada merece um lugar no seu horizonte deste ano?",
    "Se esta semana tivesse apenas três conquistas, quais seriam?",
    "Qual pequeno hábito de hoje se soma até formar a vida que você quer?",
    "O que você está adiando só porque o primeiro passo ainda parece nebuloso?",
    "Com quem você adoraria se reconectar antes de o mês acabar?",
    "O que pareceria leve se você simplificasse pela metade?",
    "Qual tarefa da sua lista te traz energia em vez de drenar?",
    "Qual habilidade transformaria a sua próxima década se você a praticasse toda semana?",
    "Como é uma noite calma e bem aproveitada hoje?",
    "Qual promessa a si mesmo merece prioridade sobre a correria urgente?",
    "Se você pudesse concluir apenas uma coisa antes de sexta-feira, qual seria?",
    "Qual projeto inacabado ainda desperta a sua curiosidade?",
    "Como você pode deixar a tarefa mais difícil de hoje dez por cento mais leve?",
    "Qual marco deste ano você vai lembrar daqui a cinco anos?",
    "O que importa o bastante para atravessar estações, e não apenas dias?",
];

const JA_PROMPTS: [&str; PROMPT_COUNT] = [
    "もし恐れがなかったら、あなたは何をしてみたいですか？",
    "今日たった一つだけやり遂げるとしたら、今週を意味のあるものにするのは何ですか？",
    "本当に大切なことのために、手放してもよい約束はどれですか？",
    "今月始めておけば、未来の自分が感謝してくれることは何でしょうか？",
    "今、必要以上に意識を奪われているものは何ですか？",
    "今年の地平に置いてみたい、思い切った目標は何ですか？",
    "今週の小さな勝利を三つだけ選ぶとしたら、それは何ですか？",
    "今日のどんな小さな習慣が、望む暮らしへと積み重なっていくでしょうか？",
    "最初の一歩が見えにくいだけで、先延ばしにしていることは何ですか？",
    "今月が終わる前に、もう一度つながりたい人は誰ですか？",
    "半分までシンプルにしたら、ぐっと軽やかになるものは何ですか？",
    "リストの中で、消耗するよりも力をくれるタスクはどれですか？",
    "毎週続けていけば、これからの十年を変えてくれるスキルは何でしょうか？",
    "今夜、穏やかで満たされた時間を過ごすとしたら、どんな夜になりますか？",
    "目先の慌ただしさよりも優先したい、自分との約束は何ですか？",
    "金曜日までに一つだけ終えられるとしたら、何を選びますか？",
    "途中のままになっているけれど、今も好奇心が湧くプロジェクトは何ですか？",
    "今日いちばん難しいタスクを、一割だけ軽くするにはどうしたらいいでしょうか？",
    "五年後にもきっと覚えている、今年の節目は何になるでしょうか？",
    "一日限りではなく、季節を越えて大切に持ち続けたいものは何ですか？",
];

const KO_PROMPTS: [&str; PROMPT_COUNT] = [
    "두려움이 없다면 지금 무엇을 해보고 싶나요?",
    "오늘 딱 한 가지만 끝낸다면, 이번 주를 의미 있게 만들어 줄 일은 무엇인가요?",
    "정말 중요한 일을 위해 내려놓아도 괜찮은 약속은 무엇인가요?",
    "이번 달에 시작해 두면 미래의 내가 고마워할 일은 무엇일까요?",
    "지금 내 관심이 필요 이상으로 쏠리고 있는 곳은 어디인가요?",
    "올해의 지평에 올려두고 싶은 대담한 목표 하나는 무엇인가요?",
    "이번 주에 딱 세 가지 성취만 남길 수 있다면 무엇을 고를까요?",
    "오늘의 어떤 작은 습관이 내가 원하는 삶으로 쌓여갈까요?",
    "첫걸음이 막막하다는 이유만으로 미루고 있는 일은 무엇인가요?",
    "이번 달이 끝나기 전에 다시 연락해 보고 싶은 사람은 누구인가요?",
    "절반으로 단순화하면 한결 수월해질 일은 무엇인가요?",
    "할 일 목록 중에서 에너지를 빼앗기보다 채워 주는 일은 무엇인가요?",
    "매주 꾸준히 연습한다면 앞으로의 10년을 바꿔 놓을 기술은 무엇일까요?",
    "오늘 저녁, 차분하고 알차게 보낸 시간은 어떤 모습일까요?",
    "당장 급해 보이는 소음보다 우선해야 할 나와의 약속은 무엇인가요?",
    "금요일 전까지 단 한 가지만 마무리할 수 있다면 무엇을 택할까요?",
    "아직 끝내지 못했지만 여전히 호기심이 남는 프로젝트는 무엇인가요?",
    "오늘 가장 어려운 일을 딱 10퍼센트만 가볍게 만들 방법은 무엇일까요?",
    "5년 뒤에도 선명하게 기억날 올해의 이정표는 무엇이 될까요?",
    "하루가 아니라 계절을 넘어 품고 갈 만큼 소중한 것은 무엇인가요?",
];

const PL_PROMPTS: [&str; PROMPT_COUNT] = [
    "Co byś zrobił, gdybyś się nie bał?",
    "Jakie jedno dzisiejsze zadanie sprawiłoby, że ten tydzień miałby prawdziwy sens?",
    "Z jakiego zobowiązania możesz zrezygnować, by zrobić miejsce na to, co ważne?",
    "Za rozpoczęcie czego w tym miesiącu podziękujesz sobie w przyszłości?",
    "Dokąd ucieka dziś Twoja uwaga, choć wcale na tyle nie zasługuje?",
    "Jaki śmiały cel warto umieścić na horyzoncie tego roku?",
    "Gdyby ten tydzień miał przynieść tylko trzy wygrane — jakie by one były?",
    "Jaki drobny nawyk z dzisiaj buduje krok po kroku życie, jakiego pragniesz?",
    "Co odkładasz na później tylko dlatego, że pierwszy krok wydaje się niejasny?",
    "Z kim chciałbyś odnowić kontakt, zanim skończy się ten miesiąc?",
    "Co stałoby się lekkie, gdybyś uprościł to o połowę?",
    "Które zadanie z Twojej listy dodaje Ci energii, zamiast ją odbierać?",
    "Jaka umiejętność odmieniłaby Twoją następną dekadę, gdybyś ćwiczył ją co tydzień?",
    "Jak wygląda spokojny, dobrze spędzony wieczór właśnie dzisiaj?",
    "Która obietnica dana sobie zasługuje na pierwszeństwo przed pilnym zgiełkiem?",
    "Gdybyś przed piątkiem mógł dokończyć tylko jedną rzecz — co by to było?",
    "Który niedokończony projekt wciąż budzi w Tobie ciekawość?",
    "Jak możesz sprawić, by najtrudniejsze dzisiejsze zadanie stało się o dziesięć procent lżejsze?",
    "Który kamień milowy z tego roku zapamiętasz jeszcze za pięć lat?",
    "Co jest na tyle ważne, by nieść to przez pory roku, a nie tylko przez dni?",
];

const IT_PROMPTS: [&str; PROMPT_COUNT] = [
    "Cosa faresti se non avessi paura?",
    "Quale singola attività di oggi renderebbe questa settimana davvero significativa?",
    "Quale impegno puoi lasciare andare per fare spazio a ciò che conta?",
    "Di cosa ti ringrazierà il tuo io futuro per aver iniziato questo mese?",
    "Dove sta andando la tua attenzione che in realtà ne merita molta meno?",
    "Qual è un obiettivo coraggioso che vale la pena mettere sull'orizzonte di quest'anno?",
    "Se questa settimana avesse solo tre traguardi, quali sarebbero?",
    "Quale piccola abitudine di oggi si somma fino a creare la vita che desideri?",
    "Cosa stai rimandando solo perché il primo passo sembra ancora poco chiaro?",
    "Con chi ti piacerebbe riallacciare i contatti prima che finisca il mese?",
    "Cosa sembrerebbe naturale e leggero se lo semplificassi della metà?",
    "Quale attività nella tua lista ti dà energia invece di togliertela?",
    "Quale competenza trasformerebbe il tuo prossimo decennio se la praticassi ogni settimana?",
    "Come immagini una serata calma e ben spesa proprio stasera?",
    "Quale promessa fatta a te stesso merita priorità sul rumore delle urgenze?",
    "Se potessi portare a termine una sola cosa prima di venerdì, quale sarebbe?",
    "Quale progetto incompiuto accende ancora la tua curiosità?",
    "Come puoi rendere il compito più difficile di oggi più leggero del dieci per cento?",
    "Quale traguardo di quest'anno ricorderai ancora tra cinque anni?",
    "Cosa conta abbastanza da attraversare le stagioni, e non solo i giorni?",
];

const TR_PROMPTS: [&str; PROMPT_COUNT] = [
    "Korkmasaydın ne yapardın?",
    "Bugün yapacağın hangi tek iş bu haftayı gerçekten anlamlı kılar?",
    "Asıl önemli olana yer açmak için hangi sorumluluğu bırakabilirsin?",
    "Bu ay başlarsan gelecekteki halin sana ne için teşekkür eder?",
    "Dikkatin şu an bu kadarını hak etmeyen nereye gidiyor?",
    "Bu yılın ufkuna koymaya değer cesur bir hedefin ne?",
    "Bu haftanın sadece üç kazanımı olsaydı, bunlar neler olurdu?",
    "Bugünkü hangi küçük alışkanlık zamanla istediğin hayatı kurar?",
    "Sırf ilk adımı belirsiz görünüyor diye neyi erteliyorsun?",
    "Bu ay bitmeden kiminle yeniden bağ kurmak istersin?",
    "Yarı yarıya sadeleştirsen ne çok daha zahmetsiz görünürdü?",
    "Listendeki hangi iş enerjini tüketmek yerine sana enerji veriyor?",
    "Her hafta çalışsan önümüzdeki on yılını dönüştürecek beceri hangisi?",
    "Bu akşam sakin ve dolu dolu geçen bir akşam senin için nasıl görünür?",
    "Kendine verdiğin hangi söz, acil gürültünün önünde önceliği hak ediyor?",
    "Cumadan önce yalnızca tek bir şeyi bitirebilsen, bu hangisi olurdu?",
    "Yarım kalmış hangi proje içinde hâlâ merak uyandırıyor?",
    "Bugünün en zor işini yüzde on daha hafif hale nasıl getirebilirsin?",
    "Bu yılki hangi dönüm noktasını beş yıl sonra bile hatırlayacaksın?",
    "Sadece günleri değil, mevsimleri aşarak taşımaya değer olan ne?",
];

pub(crate) fn prompt_for(locale: Locale, index: usize) -> &'static str {
    let table = match locale {
        Locale::En => &EN_PROMPTS,
        Locale::Ru => &RU_PROMPTS,
        Locale::ZhCn => &ZH_CN_PROMPTS,
        Locale::ZhTw => &ZH_TW_PROMPTS,
        Locale::De => &DE_PROMPTS,
        Locale::Es => &ES_PROMPTS,
        Locale::Fr => &FR_PROMPTS,
        Locale::PtBr => &PT_BR_PROMPTS,
        Locale::Ja => &JA_PROMPTS,
        Locale::Ko => &KO_PROMPTS,
        Locale::Pl => &PL_PROMPTS,
        Locale::It => &IT_PROMPTS,
        Locale::Tr => &TR_PROMPTS,
    };
    table[index % table.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_locales_have_20_non_empty_prompts_and_wrap() {
        assert_eq!(prompt_for(Locale::Ru, 0), "Что бы вы сделали, если бы ничего не боялись?");
        assert_eq!(prompt_for(Locale::En, 0), "What would you do if you weren't afraid?");
        assert_eq!(prompt_for(Locale::ZhCn, 0), "如果无所畏惧，你会做什么？");
        for locale in Locale::available() {
            for idx in 0..PROMPT_COUNT {
                assert!(!prompt_for(locale, idx).trim().is_empty());
            }
            assert_eq!(prompt_for(locale, PROMPT_COUNT), prompt_for(locale, 0));
        }
    }
}
