//! Curated timeless quotes about time, localized across all supported locales.

use chrono::{Datelike, NaiveDate};
use fern_i18n::Locale;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    pub text: &'static str,
    pub author: &'static str,
}

pub const QUOTE_COUNT: usize = 24;

const EN_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "It is not that we have a short time to live, but that we waste a lot of it.",
        author: "Seneca",
    },
    Quote {
        text: "You could leave life right now. Let that determine what you do and say and think.",
        author: "Marcus Aurelius",
    },
    Quote {
        text: "The distinction between the past, present and future is only a stubbornly persistent illusion.",
        author: "Albert Einstein",
    },
    Quote {
        text: "Lost time is never found again.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Your time is limited, so don't waste it living someone else's life.",
        author: "Steve Jobs",
    },
    Quote {
        text: "Time is not an object, but an idea.",
        author: "Fyodor Dostoevsky",
    },
    Quote {
        text: "The two most powerful warriors are patience and time.",
        author: "Leo Tolstoy",
    },
    Quote {
        text: "If you love life, don't waste time, for time is what life is made up of.",
        author: "Bruce Lee",
    },
    Quote {
        text: "Time flows away like the water in the river, never ceasing day or night.",
        author: "Confucius",
    },
    Quote {
        text: "Each new hour holds new chances for new beginnings.",
        author: "Maya Angelou",
    },
    Quote {
        text: "A man who dares to waste one hour of time has not discovered the value of life.",
        author: "Charles Darwin",
    },
    Quote {
        text: "Time stays long enough for anyone who will use it.",
        author: "Leonardo da Vinci",
    },
    Quote {
        text: "Better three hours too soon than a minute too late.",
        author: "William Shakespeare",
    },
    Quote {
        text: "You must live in the present, launch yourself on every wave, find your eternity in each moment.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Just in terms of allocation of time resources, religion is not very efficient. There's a lot more I could be doing on a Sunday morning.",
        author: "Bill Gates",
    },
    Quote {
        text: "Time is my estate; time is the field I till.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "Time is what we want most, but what we use worst.",
        author: "William Penn",
    },
    Quote {
        text: "No one ever steps in the same river twice, for it is not the same river and they are not the same person.",
        author: "Heraclitus",
    },
    Quote {
        text: "Seize the day, putting as little trust as possible in tomorrow.",
        author: "Horace",
    },
    Quote {
        text: "An hour, once it lodges in the queer element of the human spirit, may be stretched to fifty or a hundred times its clock length.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "It is the time you have wasted for your rose that makes your rose so important.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "Time is a created thing. To say 'I don't have time' is like saying 'I don't want to.'",
        author: "Lao Tzu",
    },
    Quote {
        text: "Short as life is, we make it still shorter by the careless waste of time.",
        author: "Victor Hugo",
    },
    Quote {
        text: "We are born once and cannot be born twice; yet you, who are not master of tomorrow, postpone your joy.",
        author: "Epicurus",
    },
];

const RU_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "Не мало у нас времени, а много мы его теряем.",
        author: "Сенека",
    },
    Quote {
        text: "Ты можешь покинуть жизнь в любой миг. Пусть это определяет всё, что ты делаешь, говоришь и мыслишь.",
        author: "Марк Аврелий",
    },
    Quote {
        text: "Различие между прошлым, настоящим и будущим — всего лишь упорно сохраняющаяся иллюзия.",
        author: "Альберт Эйнштейн",
    },
    Quote {
        text: "Потерянного времени не воротишь.",
        author: "Бенджамин Франклин",
    },
    Quote {
        text: "Ваше время ограничено, не тратьте его, живя чужой жизнью.",
        author: "Стив Джобс",
    },
    Quote {
        text: "Время не предмет, а идея.",
        author: "Фёдор Достоевский",
    },
    Quote {
        text: "Нет на свете сильнее воинов, чем терпение и время.",
        author: "Лев Толстой",
    },
    Quote {
        text: "Если ты любишь жизнь, не трать времени зря, ведь жизнь соткана из времени.",
        author: "Брюс Ли",
    },
    Quote {
        text: "Всё течёт, как эта река, не останавливаясь ни днём, ни ночью.",
        author: "Конфуций",
    },
    Quote {
        text: "Каждый новый час несёт новые возможности для новых начинаний.",
        author: "Майя Энджелоу",
    },
    Quote {
        text: "Человек, который осмеливается потратить впустую хотя бы час времени, ещё не осознал ценности жизни.",
        author: "Чарльз Дарвин",
    },
    Quote {
        text: "Время остаётся достаточно долгим для тех, кто умеет им пользоваться.",
        author: "Леонардо да Винчи",
    },
    Quote {
        text: "Лучше на три часа раньше, чем на минуту позже.",
        author: "Уильям Шекспир",
    },
    Quote {
        text: "Живи в настоящем, бросайся на каждую волну, находи вечность в каждом мгновении.",
        author: "Генри Дэвид Торо",
    },
    Quote {
        text: "С точки зрения распределения времени религия не слишком эффективна. Воскресным утром я могу заняться куда более полезными делами.",
        author: "Билл Гейтс",
    },
    Quote {
        text: "Время — вот моё владение, время — нива моя.",
        author: "Иоганн Вольфганг фон Гёте",
    },
    Quote {
        text: "Время — это то, чего мы хотим больше всего и что используем хуже всего.",
        author: "Уильям Пенн",
    },
    Quote {
        text: "Нельзя войти в одну и ту же реку дважды: ни река, ни человек уже не те.",
        author: "Гераклит",
    },
    Quote {
        text: "Лови день, как можно меньше доверяя завтрашнему.",
        author: "Гораций",
    },
    Quote {
        text: "Час, попав в причудливую стихию человеческого духа, способен растянуться в пятьдесят или сто раз.",
        author: "Вирджиния Вулф",
    },
    Quote {
        text: "Твоя роза так дорога тебе потому, что ты отдавал ей всё своё время.",
        author: "Антуан де Сент-Экзюпери",
    },
    Quote {
        text: "Время — вещь сотворённая. Сказать «у меня нет времени» — всё равно что сказать «я не хочу».",
        author: "Лао-цзы",
    },
    Quote {
        text: "Жизнь и без того коротка, а мы делаем её ещё короче, беспечно растрачивая время.",
        author: "Виктор Гюго",
    },
    Quote {
        text: "Мы рождаемся лишь однажды и не можем родиться вновь; ты же, не властный над завтрашним днём, откладываешь радость.",
        author: "Эпикур",
    },
];

const ZH_CN_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "不是我们拥有的生命太短，而是我们浪费的时间太多。",
        author: "塞涅卡",
    },
    Quote {
        text: "你随时可能离开人世。让这个念头决定你的一言一行与所思所想。",
        author: "马可·奥勒留",
    },
    Quote {
        text: "过去、现在与未来之间的区别，不过是一种挥之不去的顽固幻觉。",
        author: "阿尔伯特·爱因斯坦",
    },
    Quote {
        text: "逝去的光阴一去不复返。",
        author: "本杰明·富兰克林",
    },
    Quote {
        text: "你的时间有限，不要浪费在重复别人的生活上。",
        author: "史蒂夫·乔布斯",
    },
    Quote {
        text: "时间不是实体，而是一种观念。",
        author: "费奥多尔·陀思妥耶夫斯基",
    },
    Quote {
        text: "世上最强大的两位战士，是耐心与时间。",
        author: "列夫·托尔斯泰",
    },
    Quote {
        text: "如果你热爱生命，就不要浪费时间，因为生命正是由时间构成的。",
        author: "李小龙",
    },
    Quote {
        text: "逝者如斯夫，不舍昼夜。",
        author: "孔子",
    },
    Quote {
        text: "每一个崭新的小时，都蕴藏着重新开始的新契机。",
        author: "玛雅·安吉罗",
    },
    Quote {
        text: "敢于浪费哪怕一小时时间的人，还没有真正懂得生命的价值。",
        author: "查尔斯·达尔文",
    },
    Quote {
        text: "对于善用时间的人而言，时间总是足够充裕。",
        author: "列奥纳多·达·芬奇",
    },
    Quote {
        text: "宁可早到三小时，不可迟到一分钟。",
        author: "威廉·莎士比亚",
    },
    Quote {
        text: "要活在当下，迎着每一朵浪花前行，在每一个瞬间寻得永恒。",
        author: "亨利·戴维·梭罗",
    },
    Quote {
        text: "仅从时间资源的分配来看，宗教并不算高效。周日清晨我还有许多更值得做的事。",
        author: "比尔·盖茨",
    },
    Quote {
        text: "时间是我的领地，时间是我耕耘的田野。",
        author: "约翰·沃尔夫冈·冯·歌德",
    },
    Quote {
        text: "时间是我们最渴望拥有、却最不善珍惜的东西。",
        author: "威廉·佩恩",
    },
    Quote {
        text: "人不能两次踏入同一条河流，因为河水已变，人亦非昨。",
        author: "赫拉克利特",
    },
    Quote {
        text: "把握今日，尽量少寄望于明日。",
        author: "贺拉斯",
    },
    Quote {
        text: "一个小时一旦落入人类心灵的奇异世界，便可能拉长至钟表刻度的五十倍甚至百倍。",
        author: "弗吉尼亚·伍尔夫",
    },
    Quote {
        text: "正是你为玫瑰花费的时间，才使你的玫瑰变得如此重要。",
        author: "安托万·德·圣埃克苏佩里",
    },
    Quote {
        text: "时间是人创造的尺度。说“没有时间”，往往只是在说“不愿如此”。",
        author: "老子",
    },
    Quote {
        text: "人生本已短暂，我们却因漫不经心地挥霍时间而令它更加短促。",
        author: "维克多·雨果",
    },
    Quote {
        text: "人生只有一次，无法重来；而你既不能主宰明天，又何必推迟今日的喜悦。",
        author: "伊壁鸠鲁",
    },
];

const ZH_TW_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "不是我們擁有的生命太短，而是我們浪費的時間太多。",
        author: "塞內卡",
    },
    Quote {
        text: "你隨時可能離開人世。讓這個念頭決定你的一言一行與所思所想。",
        author: "馬可·奧勒留",
    },
    Quote {
        text: "過去、現在與未來之間的區別，不過是一種揮之不去的頑固幻覺。",
        author: "阿爾伯特·愛因斯坦",
    },
    Quote {
        text: "逝去的光陰一去不復返。",
        author: "班傑明·富蘭克林",
    },
    Quote {
        text: "你的時間有限，不要浪費在重複別人的生活上。",
        author: "史蒂夫·賈伯斯",
    },
    Quote {
        text: "時間不是實體，而是一種觀念。",
        author: "費奧多爾·杜斯妥也夫斯基",
    },
    Quote {
        text: "世上最強大的兩位戰士，是耐心與時間。",
        author: "列夫·托爾斯泰",
    },
    Quote {
        text: "如果你熱愛生命，就不要浪費時間，因為生命正是由時間構成的。",
        author: "李小龍",
    },
    Quote {
        text: "逝者如斯夫，不舍晝夜。",
        author: "孔子",
    },
    Quote {
        text: "每一個嶄新的小時，都蘊藏著重新開始的新契機。",
        author: "瑪雅·安吉羅",
    },
    Quote {
        text: "敢於浪費哪怕一小時時間的人，還沒有真正懂得生命的價值。",
        author: "查爾斯·達爾文",
    },
    Quote {
        text: "對於善用時間的人而言，時間總是足夠充裕。",
        author: "李奧納多·達文西",
    },
    Quote {
        text: "寧可早到三小時，不可遲到一分鐘。",
        author: "威廉·莎士比亞",
    },
    Quote {
        text: "要活在當下，迎著每一朵浪花前行，在每一個瞬間尋得永恆。",
        author: "亨利·戴維·梭羅",
    },
    Quote {
        text: "僅從時間資源的分配來看，宗教並不算高效。週日清晨我還有許多更值得做的事。",
        author: "比爾·蓋茲",
    },
    Quote {
        text: "時間是我的領地，時間是我耕耘的田野。",
        author: "約翰·沃爾夫岡·馮·歌德",
    },
    Quote {
        text: "時間是我們最渴望擁有、卻最不善珍惜的東西。",
        author: "威廉·佩恩",
    },
    Quote {
        text: "人不能兩次踏入同一條河流，因為河水已變，人亦非昨。",
        author: "赫拉克利特",
    },
    Quote {
        text: "把握今日，盡量少寄望於明日。",
        author: "賀拉斯",
    },
    Quote {
        text: "一個小時一旦落入人類心靈的奇異世界，便可能拉長至鐘錶刻度的五十倍甚至百倍。",
        author: "維吉尼亞·吳爾芙",
    },
    Quote {
        text: "正是你為玫瑰花費的時間，才使你的玫瑰變得如此重要。",
        author: "安東尼·德·聖修伯里",
    },
    Quote {
        text: "時間是人創造的尺度。說「沒有時間」，往往只是在說「不願如此」。",
        author: "老子",
    },
    Quote {
        text: "人生本已短暫，我們卻因漫不經心地揮霍時間而令它更加短促。",
        author: "維克多·雨果",
    },
    Quote {
        text: "人生只有一次，無法重來；而你既不能主宰明天，又何必推遲今日的喜悅。",
        author: "伊比鳩魯",
    },
];

const DE_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "Es ist nicht wenig Zeit, die wir haben, sondern viel Zeit, die wir nicht nutzen.",
        author: "Seneca",
    },
    Quote {
        text: "Du könntest das Leben schon jetzt verlassen. Lass dies bestimmen, was du tust, sagst und denkst.",
        author: "Mark Aurel",
    },
    Quote {
        text: "Der Unterschied zwischen Vergangenheit, Gegenwart und Zukunft ist nur eine hartnäckige Illusion.",
        author: "Albert Einstein",
    },
    Quote {
        text: "Verlorene Zeit wird nie wieder gefunden.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Deine Zeit ist begrenzt, also verschwende sie nicht damit, das Leben eines anderen zu leben.",
        author: "Steve Jobs",
    },
    Quote {
        text: "Die Zeit ist kein Gegenstand, sondern eine Idee.",
        author: "Fjodor Dostojewski",
    },
    Quote {
        text: "Die beiden mächtigsten Krieger sind Geduld und Zeit.",
        author: "Lew Tolstoi",
    },
    Quote {
        text: "Wenn du das Leben liebst, verschwende keine Zeit, denn aus Zeit besteht das Leben.",
        author: "Bruce Lee",
    },
    Quote {
        text: "Alles fließt dahin wie das Wasser dieses Flusses, ohne Unterlass bei Tag und Nacht.",
        author: "Konfuzius",
    },
    Quote {
        text: "Jede neue Stunde birgt neue Chancen für neue Anfänge.",
        author: "Maya Angelou",
    },
    Quote {
        text: "Wer es wagt, eine einzige Stunde zu verschwenden, hat den Wert des Lebens noch nicht erkannt.",
        author: "Charles Darwin",
    },
    Quote {
        text: "Die Zeit bleibt lange genug für jeden, der sie zu nutzen weiß.",
        author: "Leonardo da Vinci",
    },
    Quote {
        text: "Lieber drei Stunden zu früh als eine Minute zu spät.",
        author: "William Shakespeare",
    },
    Quote {
        text: "Lebe in der Gegenwart, wirf dich in jede Welle und finde deine Ewigkeit in jedem Augenblick.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Was die Einteilung von Zeitressourcen angeht, ist Religion nicht sehr effizient. An einem Sonntagmorgen könnte ich weitaus mehr tun.",
        author: "Bill Gates",
    },
    Quote {
        text: "Die Zeit ist mein Besitz, mein Acker ist die Zeit.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "Zeit ist das, was wir am meisten wollen, aber am schlechtesten nutzen.",
        author: "William Penn",
    },
    Quote {
        text: "Niemand steigt zweimal in denselben Fluss, denn weder ist es derselbe Fluss noch derselbe Mensch.",
        author: "Heraklit",
    },
    Quote {
        text: "Pflücke den Tag und vertraue so wenig wie möglich auf den kommenden.",
        author: "Horaz",
    },
    Quote {
        text: "Eine Stunde kann, sobald sie sich im seltsamen Element des menschlichen Geistes niederlässt, auf das Fünfzig- oder Hundertfache ihrer Uhrzeit gedehnt werden.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "Die Zeit, die du für deine Rose verloren hast, macht deine Rose so wichtig.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "Zeit ist etwas Erschaffenes. Zu sagen „Ich habe keine Zeit“ ist, als sagte man „Ich will nicht“.",
        author: "Laotse",
    },
    Quote {
        text: "So kurz das Leben auch ist, wir machen es noch kürzer durch leichtfertige Verschwendung der Zeit.",
        author: "Victor Hugo",
    },
    Quote {
        text: "Wir werden nur einmal geboren und können nicht ein zweites Mal geboren werden; doch du, der du nicht Herr über das Morgen bist, schiebst die Freude auf.",
        author: "Epikur",
    },
];

const ES_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "No es que tengamos poco tiempo, sino que perdemos mucho.",
        author: "Séneca",
    },
    Quote {
        text: "Podrías dejar la vida ahora mismo. Deja que eso determine lo que haces, dices y piensas.",
        author: "Marco Aurelio",
    },
    Quote {
        text: "La distinción entre el pasado, el presente y el futuro es solo una ilusión obstinadamente persistente.",
        author: "Albert Einstein",
    },
    Quote {
        text: "El tiempo perdido nunca vuelve a encontrarse.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Tu tiempo es limitado, así que no lo desperdicies viviendo la vida de alguien más.",
        author: "Steve Jobs",
    },
    Quote {
        text: "El tiempo no es un objeto, sino una idea.",
        author: "Fiódor Dostoyevski",
    },
    Quote {
        text: "Los dos guerreros más poderosos son la paciencia y el tiempo.",
        author: "León Tolstói",
    },
    Quote {
        text: "Si amas la vida, no malgastes el tiempo, porque de tiempo está hecha la vida.",
        author: "Bruce Lee",
    },
    Quote {
        text: "El tiempo fluye como el agua del río, sin cesar ni de día ni de noche.",
        author: "Confucio",
    },
    Quote {
        text: "Cada nueva hora encierra nuevas oportunidades para nuevos comienzos.",
        author: "Maya Angelou",
    },
    Quote {
        text: "Quien se atreve a desperdiciar una hora de su tiempo aún no ha descubierto el valor de la vida.",
        author: "Charles Darwin",
    },
    Quote {
        text: "El tiempo dura lo suficiente para cualquiera que sepa aprovecharlo.",
        author: "Leonardo da Vinci",
    },
    Quote {
        text: "Más vale llegar tres horas antes que un minuto tarde.",
        author: "William Shakespeare",
    },
    Quote {
        text: "Debes vivir en el presente, lanzarte en cada ola y hallar tu eternidad en cada instante.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Solo en términos de asignación de recursos de tiempo, la religión no es muy eficiente. Hay muchas más cosas que podría hacer un domingo por la mañana.",
        author: "Bill Gates",
    },
    Quote {
        text: "El tiempo es mi patrimonio; el tiempo es el campo que labro.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "El tiempo es lo que más deseamos, pero lo que peor empleamos.",
        author: "William Penn",
    },
    Quote {
        text: "Nadie se baña dos veces en el mismo río, porque ni el río es el mismo ni la persona es la misma.",
        author: "Heráclito",
    },
    Quote {
        text: "Aprovecha el día, confiando lo menos posible en el mañana.",
        author: "Horacio",
    },
    Quote {
        text: "Una hora, una vez que se aloja en el extraño elemento del espíritu humano, puede estirarse hasta cincuenta o cien veces la duración que marca el reloj.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "Fue el tiempo que pasaste con tu rosa lo que la hizo tan importante.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "El tiempo es algo creado. Decir «no tengo tiempo» equivale a decir «no quiero».",
        author: "Lao-Tse",
    },
    Quote {
        text: "Por breve que sea la vida, la hacemos aún más breve al malgastar el tiempo sin cuidado.",
        author: "Victor Hugo",
    },
    Quote {
        text: "Nacemos una sola vez y no podemos nacer dos; sin embargo tú, que no eres dueño del mañana, aplazas la alegría.",
        author: "Epicuro",
    },
];

const FR_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "Ce n'est pas que nous disposions de peu de temps, c'est que nous en perdons beaucoup.",
        author: "Sénèque",
    },
    Quote {
        text: "Tu pourrais quitter la vie dès cet instant. Que cette pensée règle chacun de tes actes, de tes paroles et de tes pensées.",
        author: "Marc Aurèle",
    },
    Quote {
        text: "La distinction entre le passé, le présent et l'avenir n'est qu'une illusion, aussi tenace soit-elle.",
        author: "Albert Einstein",
    },
    Quote {
        text: "Le temps perdu ne se retrouve jamais.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Votre temps est limité, ne le gâchez pas en vivant la vie de quelqu'un d'autre.",
        author: "Steve Jobs",
    },
    Quote {
        text: "Le temps n'est pas un objet, mais une idée.",
        author: "Fiodor Dostoïevski",
    },
    Quote {
        text: "Les deux guerriers les plus puissants sont la patience et le temps.",
        author: "Léon Tolstoï",
    },
    Quote {
        text: "Si vous aimez la vie, ne gaspillez pas le temps, car c'est de temps que la vie est faite.",
        author: "Bruce Lee",
    },
    Quote {
        text: "Tout s'écoule comme l'eau de cette rivière, sans jamais s'arrêter ni le jour ni la nuit.",
        author: "Confucius",
    },
    Quote {
        text: "Chaque nouvelle heure recèle de nouvelles chances pour de nouveaux départs.",
        author: "Maya Angelou",
    },
    Quote {
        text: "L'homme qui ose gaspiller une heure de son temps n'a pas encore découvert la valeur de la vie.",
        author: "Charles Darwin",
    },
    Quote {
        text: "Le temps reste assez longtemps pour quiconque sait l'utiliser.",
        author: "Léonard de Vinci",
    },
    Quote {
        text: "Mieux vaut trois heures trop tôt qu'une minute trop tard.",
        author: "William Shakespeare",
    },
    Quote {
        text: "Vis dans le présent, élance-toi sur chaque vague et trouve ton éternité dans chaque instant.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Rien qu'en termes d'allocation du temps, la religion n'est pas très efficace. Il y a bien d'autres choses que je pourrais faire un dimanche matin.",
        author: "Bill Gates",
    },
    Quote {
        text: "Le temps est mon domaine, le temps est le champ que je laboure.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "Le temps est ce que nous désirons le plus, et ce que nous utilisons le plus mal.",
        author: "William Penn",
    },
    Quote {
        text: "On ne se baigne jamais deux fois dans le même fleuve, car ce n'est plus le même fleuve ni le même être humain.",
        author: "Héraclite",
    },
    Quote {
        text: "Cueille le jour présent sans te fier au lendemain.",
        author: "Horace",
    },
    Quote {
        text: "Une heure, une fois logée dans l'étrange élément de l'esprit humain, peut s'étirer jusqu'à cinquante ou cent fois sa durée d'horloge.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "C'est le temps que tu as perdu pour ta rose qui fait ta rose si importante.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "Le temps est une chose créée. Dire « je n'ai pas le temps », c'est comme dire « je ne veux pas ».",
        author: "Lao Tseu",
    },
    Quote {
        text: "Si courte que soit la vie, nous la rendons encore plus courte par le gaspillage insouciant du temps.",
        author: "Victor Hugo",
    },
    Quote {
        text: "Nous ne naissons qu'une fois et ne pouvons naître deux fois ; et pourtant toi, qui n'es pas maître de demain, tu remets la joie à plus tard.",
        author: "Épicure",
    },
];

const PT_BR_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "Não é que tenhamos pouco tempo para viver, mas sim que desperdiçamos muito dele.",
        author: "Sêneca",
    },
    Quote {
        text: "Você pode deixar a vida neste exato momento. Que isso determine o que você faz, diz e pensa.",
        author: "Marco Aurélio",
    },
    Quote {
        text: "A distinção entre passado, presente e futuro é apenas uma ilusão teimosamente persistente.",
        author: "Albert Einstein",
    },
    Quote {
        text: "O tempo perdido nunca mais é encontrado.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Seu tempo é limitado, então não o desperdice vivendo a vida de outra pessoa.",
        author: "Steve Jobs",
    },
    Quote {
        text: "O tempo não é um objeto, mas uma ideia.",
        author: "Fiódor Dostoiévski",
    },
    Quote {
        text: "Os dois guerreiros mais poderosos são a paciência e o tempo.",
        author: "Liev Tolstói",
    },
    Quote {
        text: "Se você ama a vida, não desperdice o tempo, pois é de tempo que a vida é feita.",
        author: "Bruce Lee",
    },
    Quote {
        text: "O tempo flui como a água do rio, sem cessar nem de dia nem de noite.",
        author: "Confúcio",
    },
    Quote {
        text: "Cada nova hora guarda novas chances para novos recomeços.",
        author: "Maya Angelou",
    },
    Quote {
        text: "Quem ousa desperdiçar uma hora de seu tempo ainda não descobriu o valor da vida.",
        author: "Charles Darwin",
    },
    Quote {
        text: "O tempo dura o bastante para quem sabe aproveitá-lo.",
        author: "Leonardo da Vinci",
    },
    Quote {
        text: "Melhor chegar três horas adiantado do que um minuto atrasado.",
        author: "William Shakespeare",
    },
    Quote {
        text: "Viva no presente, lance-se em cada onda e encontre a eternidade em cada instante.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Em termos de alocação de tempo, a religião não é muito eficiente. Há muito mais que eu poderia fazer numa manhã de domingo.",
        author: "Bill Gates",
    },
    Quote {
        text: "O tempo é o meu patrimônio; o tempo é o campo que cultivo.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "O tempo é o que mais desejamos, mas o que pior usamos.",
        author: "William Penn",
    },
    Quote {
        text: "Ninguém entra duas vezes no mesmo rio, pois nem o rio é o mesmo nem a pessoa é a mesma.",
        author: "Heráclito",
    },
    Quote {
        text: "Aproveite o dia, confiando o mínimo possível no amanhã.",
        author: "Horácio",
    },
    Quote {
        text: "Uma hora, uma vez alojada no estranho elemento do espírito humano, pode se estender por cinquenta ou cem vezes a duração marcada no relógio.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "Foi o tempo que dedicaste à tua rosa que a fez tão importante.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "O tempo é algo criado. Dizer \"não tenho tempo\" é como dizer \"não quero\".",
        author: "Lao Tsé",
    },
    Quote {
        text: "Por mais curta que seja a vida, nós a tornamos ainda mais curta pelo desperdício descuidado do tempo.",
        author: "Victor Hugo",
    },
    Quote {
        text: "Nascemos uma só vez e não podemos nascer duas; ainda assim tu, que não és senhor do amanhã, adias a alegria.",
        author: "Epicuro",
    },
];

const JA_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "私たちの生きる時間が短いのではない。私たちが多くの時間を浪費しているのだ。",
        author: "セネカ",
    },
    Quote {
        text: "あなたは今この瞬間にも人生を去りうる。そのことを、自らの行いと言葉と思考の指針とせよ。",
        author: "マルクス・アウレリウス",
    },
    Quote {
        text: "過去・現在・未来の区別は、どれほど根強くとも幻想にすぎない。",
        author: "アルベルト・アインシュタイン",
    },
    Quote {
        text: "失われた時は二度と戻らない。",
        author: "ベンジャミン・フランクリン",
    },
    Quote {
        text: "あなたの時間は限られている。だから他人の人生を生きて無駄にしてはいけない。",
        author: "スティーブ・ジョブズ",
    },
    Quote {
        text: "時間は物体ではなく、観念である。",
        author: "フョードル・ドストエフスキー",
    },
    Quote {
        text: "最も強大な二人の戦士は、忍耐と時間である。",
        author: "レフ・トルストイ",
    },
    Quote {
        text: "人生を愛するなら、時間を無駄にするな。人生は時間でできているのだから。",
        author: "ブルース・リー",
    },
    Quote {
        text: "逝く者は斯くの如きか、昼夜を舎かず。",
        author: "孔子",
    },
    Quote {
        text: "新しい一時間ごとに、新しい始まりの機会が宿っている。",
        author: "マヤ・アンジェロウ",
    },
    Quote {
        text: "一時間たりとも平気で無駄にする者は、まだ人生の価値を知らない。",
        author: "チャールズ・ダーウィン",
    },
    Quote {
        text: "時間とは、それを活かそうとする者にとっては十分に長く留まるものである。",
        author: "レオナルド・ダ・ヴィンチ",
    },
    Quote {
        text: "一分遅れるよりは、三時間早すぎる方がよい。",
        author: "ウィリアム・シェイクスピア",
    },
    Quote {
        text: "今を生き、あらゆる波に身を投じ、一つひとつの瞬間に永遠を見出せ。",
        author: "ヘンリー・デイヴィッド・ソロー",
    },
    Quote {
        text: "時間という資源の配分だけで言えば、宗教はあまり効率的ではない。日曜の朝にできることはもっとたくさんある。",
        author: "ビル・ゲイツ",
    },
    Quote {
        text: "時間は私の財産、時間は私が耕す畑である。",
        author: "ヨハン・ヴォルフガング・フォン・ゲーテ",
    },
    Quote {
        text: "時間は私たちが最も欲しがりながら、最も下手な使い方をするものである。",
        author: "ウィリアム・ペン",
    },
    Quote {
        text: "人は同じ川に二度入ることはできない。川も人も、もはや同じではないのだから。",
        author: "ヘラクレイトス",
    },
    Quote {
        text: "その日を摘め、明日を信じることはできる限り少なくせよ。",
        author: "ホラティウス",
    },
    Quote {
        text: "一時間というものは、ひとたび人間の精神という不思議な領域に宿ると、時計の長さの五十倍にも百倍にも引き伸ばされうる。",
        author: "ヴァージニア・ウルフ",
    },
    Quote {
        text: "きみがバラのために費やした時間こそが、バラをそれほど大切なものにしているんだよ。",
        author: "アントワーヌ・ド・サン＝テグジュペリ",
    },
    Quote {
        text: "時間とは創られたものだ。「時間がない」と言うのは、「やりたくない」と言うのと同じである。",
        author: "老子",
    },
    Quote {
        text: "人生はただでさえ短いのに、私たちは不注意な時間の浪費によってそれをさらに短くしている。",
        author: "ヴィクトル・ユーゴー",
    },
    Quote {
        text: "人は一度しか生まれず、二度生まれることはできない。それなのに、明日を支配できぬあなたが喜びを先延ばしにしている。",
        author: "エピクロス",
    },
];

const KO_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "우리에게 주어진 시간이 짧은 것이 아니라, 우리가 낭비하는 시간이 많은 것이다.",
        author: "세네카",
    },
    Quote {
        text: "너는 지금 당장 삶을 떠날 수도 있다. 그 사실이 너의 모든 행동과 말과 생각을 결정하게 하라.",
        author: "마르쿠스 아우렐리우스",
    },
    Quote {
        text: "과거, 현재, 미래의 구분은 완고하게 지속되는 환상일 뿐이다.",
        author: "알베르트 아인슈타인",
    },
    Quote {
        text: "잃어버린 시간은 결코 되찾을 수 없다.",
        author: "벤저민 프랭클린",
    },
    Quote {
        text: "당신의 시간은 한정되어 있다. 그러니 다른 사람의 인생을 살며 시간을 낭비하지 마라.",
        author: "스티브 잡스",
    },
    Quote {
        text: "시간은 사물이 아니라 관념이다.",
        author: "표도르 도스토옙스키",
    },
    Quote {
        text: "가장 강력한 두 전사는 인내와 시간이다.",
        author: "레프 톨스토이",
    },
    Quote {
        text: "삶을 사랑한다면 시간을 낭비하지 마라. 시간은 삶을 이루는 재료이기 때문이다.",
        author: "이소룡",
    },
    Quote {
        text: "흐르는 것은 이 강물과 같구나, 밤낮을 쉬지 않는도다.",
        author: "공자",
    },
    Quote {
        text: "매 새로운 시간에는 새로운 시작을 위한 새로운 기회가 담겨 있다.",
        author: "마야 안젤루",
    },
    Quote {
        text: "감히 한 시간이라도 낭비하는 사람은 아직 삶의 가치를 깨닫지 못한 것이다.",
        author: "찰스 다윈",
    },
    Quote {
        text: "시간을 활용할 줄 아는 사람에게는 시간이 언제나 충분히 머물러 준다.",
        author: "레오나르도 다 빈치",
    },
    Quote {
        text: "1분 늦는 것보다 3시간 일찍 도착하는 편이 낫다.",
        author: "윌리엄 셰익스피어",
    },
    Quote {
        text: "현재를 살아라. 모든 물결에 몸을 던지고, 매 순간 속에서 영원을 발견하라.",
        author: "헨리 데이비드 소로",
    },
    Quote {
        text: "시간 자원의 배분이라는 면에서만 보면 종교는 그다지 효율적이지 않다. 일요일 아침에 내가 할 수 있는 일은 훨씬 더 많다.",
        author: "빌 게이츠",
    },
    Quote {
        text: "시간은 나의 재산이며, 내가 일구는 밭이다.",
        author: "요한 볼프강 폰 괴테",
    },
    Quote {
        text: "시간은 우리가 가장 원하면서도 가장 형편없이 쓰는 것이다.",
        author: "윌리엄 펜",
    },
    Quote {
        text: "누구도 같은 강물에 두 번 발을 담글 수 없다. 강물도 변했고 사람도 예전과 다르기 때문이다.",
        author: "헤라클레이토스",
    },
    Quote {
        text: "오늘을 붙잡아라, 내일은 가능한 한 적게 믿으면서.",
        author: "호라티우스",
    },
    Quote {
        text: "한 시간도 일단 인간 정신이라는 기묘한 영역에 스며들면 시계 길이의 오십 배나 백 배로 늘어날 수 있다.",
        author: "버지니아 울프",
    },
    Quote {
        text: "네 장미를 그토록 소중하게 만든 것은 네가 장미를 위해 들인 시간이란다.",
        author: "앙투안 드 생텍쥐페리",
    },
    Quote {
        text: "시간은 만들어진 것이다. '시간이 없다'고 말하는 것은 '하기 싫다'고 말하는 것과 같다.",
        author: "노자",
    },
    Quote {
        text: "인생은 원래 짧은데, 우리는 부주의한 시간 낭비로 그것을 더욱 짧게 만든다.",
        author: "빅토르 위고",
    },
    Quote {
        text: "우리는 단 한 번 태어나며 두 번 태어날 수 없다. 그런데도 내일의 주인이 아닌 그대는 기쁨을 미루고 있다.",
        author: "에피쿠로스",
    },
];

const PL_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "Nie mamy za mało czasu, lecz zbyt wiele go marnujemy.",
        author: "Seneka",
    },
    Quote {
        text: "Możesz opuścić życie już teraz. Niech to określa wszystko, co czynisz, mówisz i myślisz.",
        author: "Marek Aureliusz",
    },
    Quote {
        text: "Rozróżnienie między przeszłością, teraźniejszością a przyszłością jest jedynie uparcie trwającą iluzją.",
        author: "Albert Einstein",
    },
    Quote {
        text: "Stracony czas nigdy nie wraca.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Twój czas jest ograniczony, więc nie marnuj go, żyjąc cudzym życiem.",
        author: "Steve Jobs",
    },
    Quote {
        text: "Czas nie jest przedmiotem, lecz ideą.",
        author: "Fiodor Dostojewski",
    },
    Quote {
        text: "Dwaj najpotężniejsi wojownicy to cierpliwość i czas.",
        author: "Lew Tołstoj",
    },
    Quote {
        text: "Jeśli kochasz życie, nie marnuj czasu, bo czas jest tym, z czego składa się życie.",
        author: "Bruce Lee",
    },
    Quote {
        text: "Czas płynie jak woda w rzece, nie ustając ani w dzień, ani w nocy.",
        author: "Konfucjusz",
    },
    Quote {
        text: "Każda nowa godzina niesie nowe szanse na nowe początki.",
        author: "Maya Angelou",
    },
    Quote {
        text: "Człowiek, który śmie zmarnować choć jedną godzinę, nie odkrył jeszcze wartości życia.",
        author: "Karol Darwin",
    },
    Quote {
        text: "Czas trwa wystarczająco długo dla każdego, kto potrafi go wykorzystać.",
        author: "Leonardo da Vinci",
    },
    Quote {
        text: "Lepiej przyjść trzy godziny za wcześnie niż minutę za późno.",
        author: "William Szekspir",
    },
    Quote {
        text: "Żyj w teraźniejszości, rzucaj się na każdą falę i odnajduj wieczność w każdej chwili.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Patrząc wyłącznie pod kątem gospodarowania czasem, religia nie jest zbyt efektywna. W niedzielny poranek mógłbym zrobić o wiele więcej.",
        author: "Bill Gates",
    },
    Quote {
        text: "Czas jest moim majątkiem, czas jest polem, które uprawiam.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "Czas jest tym, czego pragniemy najbardziej, a z czego korzystamy najgorzej.",
        author: "William Penn",
    },
    Quote {
        text: "Nikt nie wchodzi dwa razy do tej samej rzeki, bo ani rzeka nie jest już ta sama, ani człowiek.",
        author: "Heraklit",
    },
    Quote {
        text: "Chwytaj dzień, jak najmniej ufając przyszłości.",
        author: "Horacy",
    },
    Quote {
        text: "Godzina, raz osadzona w osobliwym żywiole ludzkiego ducha, może rozciągnąć się pięćdziesięcio- lub stukrotnie ponad swój zegarowy wymiar.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "To czas, który poświęciłeś swojej róży, czyni ją tak ważną.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "Czas jest rzeczą stworzoną. Powiedzieć „nie mam czasu” to jak powiedzieć „nie chcę”.",
        author: "Laozi",
    },
    Quote {
        text: "Życie jest i tak krótkie, a my czynimy je jeszcze krótszym przez beztroskie trwonienie czasu.",
        author: "Wiktor Hugo",
    },
    Quote {
        text: "Rodzimy się tylko raz i nie możemy narodzić się po raz wtóry; a ty, nie będąc panem jutra, odkładasz radość na później.",
        author: "Epikur",
    },
];

const IT_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "Non è vero che abbiamo poco tempo: la verità è che ne perdiamo molto.",
        author: "Seneca",
    },
    Quote {
        text: "Potresti lasciare la vita in questo stesso istante. Lascia che questo determini ciò che fai, dici e pensi.",
        author: "Marco Aurelio",
    },
    Quote {
        text: "La distinzione tra passato, presente e futuro è solo un'illusione ostinatamente persistente.",
        author: "Albert Einstein",
    },
    Quote {
        text: "Il tempo perduto non si ritrova mai più.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Il vostro tempo è limitato, quindi non sprecatelo vivendo la vita di qualcun altro.",
        author: "Steve Jobs",
    },
    Quote {
        text: "Il tempo non è un oggetto, ma un'idea.",
        author: "Fëdor Dostoevskij",
    },
    Quote {
        text: "I due guerrieri più potenti sono la pazienza e il tempo.",
        author: "Lev Tolstoj",
    },
    Quote {
        text: "Se ami la vita, non sprecare il tempo, perché il tempo è la materia di cui è fatta la vita.",
        author: "Bruce Lee",
    },
    Quote {
        text: "Tutto scorre via come l'acqua di questo fiume, senza sosta né giorno né notte.",
        author: "Confucio",
    },
    Quote {
        text: "Ogni nuova ora racchiude nuove possibilità per nuovi inizi.",
        author: "Maya Angelou",
    },
    Quote {
        text: "Un uomo che osa sprecare un'ora di tempo non ha ancora scoperto il valore della vita.",
        author: "Charles Darwin",
    },
    Quote {
        text: "Il tempo dura abbastanza per chiunque voglia usarlo.",
        author: "Leonardo da Vinci",
    },
    Quote {
        text: "Meglio tre ore troppo presto che un minuto troppo tardi.",
        author: "William Shakespeare",
    },
    Quote {
        text: "Devi vivere nel presente, lanciarti su ogni onda e trovare la tua eternità in ogni istante.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Solo in termini di gestione del tempo, la religione non è molto efficiente. C'è molto altro che potrei fare la domenica mattina.",
        author: "Bill Gates",
    },
    Quote {
        text: "Il tempo è il mio patrimonio, il tempo è il campo che coltivo.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "Il tempo è ciò che desideriamo di più, ma ciò che usiamo peggio.",
        author: "William Penn",
    },
    Quote {
        text: "Nessuno scende mai due volte nello stesso fiume, perché né il fiume né la persona sono più gli stessi.",
        author: "Eraclito",
    },
    Quote {
        text: "Cogli l'attimo, confidando il meno possibile nel domani.",
        author: "Orazio",
    },
    Quote {
        text: "Un'ora, una volta depositata nello strano elemento dello spirito umano, può allungarsi fino a cinquanta o cento volte la sua durata d'orologio.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "È il tempo che hai perduto per la tua rosa che ha reso la tua rosa così importante.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "Il tempo è una cosa creata. Dire «non ho tempo» è come dire «non voglio».",
        author: "Lao Tzu",
    },
    Quote {
        text: "Per quanto breve sia la vita, la rendiamo ancora più breve sprecando il tempo con leggerezza.",
        author: "Victor Hugo",
    },
    Quote {
        text: "Si nasce una sola volta e non si può nascere due; eppure tu, che non sei padrone del domani, rinvii la gioia.",
        author: "Epicuro",
    },
];

const TR_QUOTES: [Quote; QUOTE_COUNT] = [
    Quote {
        text: "Yaşamak için kısa bir zamanımız olduğundan değil, çoğunu boşa harcadığımızdan yakınırız.",
        author: "Seneca",
    },
    Quote {
        text: "Şu an bile hayattan ayrılabilirsin. Bırak bu gerçek, ne yaptığını, ne söylediğini ve ne düşündüğünü belirlesin.",
        author: "Marcus Aurelius",
    },
    Quote {
        text: "Geçmiş, şimdi ve gelecek arasındaki ayrım yalnızca inatla süregelen bir yanılsamadır.",
        author: "Albert Einstein",
    },
    Quote {
        text: "Kaybedilen zaman asla geri bulunmaz.",
        author: "Benjamin Franklin",
    },
    Quote {
        text: "Zamanın sınırlı, bu yüzden onu başkasının hayatını yaşayarak harcama.",
        author: "Steve Jobs",
    },
    Quote {
        text: "Zaman bir nesne değil, bir düşüncedir.",
        author: "Fyodor Dostoyevski",
    },
    Quote {
        text: "En güçlü iki savaşçı sabır ve zamandır.",
        author: "Lev Tolstoy",
    },
    Quote {
        text: "Hayatı seviyorsan zamanı boşa harcama, çünkü hayatı oluşturan şey zamandır.",
        author: "Bruce Lee",
    },
    Quote {
        text: "Zaman bir nehrin suyu gibi gece gündüz durmaksızın akıp gider.",
        author: "Konfüçyüs",
    },
    Quote {
        text: "Her yeni saat, yeni başlangıçlar için yeni fırsatlar barındırır.",
        author: "Maya Angelou",
    },
    Quote {
        text: "Bir saatini bile boşa harcamaya cüret eden kişi, hayatın değerini henüz kavrayamamıştır.",
        author: "Charles Darwin",
    },
    Quote {
        text: "Zaman, onu kullanmayı bilen herkes için yeterince uzun kalır.",
        author: "Leonardo da Vinci",
    },
    Quote {
        text: "Bir dakika geç kalmaktansa üç saat erken gelmek yeğdir.",
        author: "William Shakespeare",
    },
    Quote {
        text: "Şimdide yaşamalısın, her dalgaya atılmalı ve her anda kendi sonsuzluğunu bulmalısın.",
        author: "Henry David Thoreau",
    },
    Quote {
        text: "Sadece zaman kaynaklarının dağılımı açısından bakıldığında din pek verimli değildir. Pazar sabahı yapabileceğim çok daha fazla şey var.",
        author: "Bill Gates",
    },
    Quote {
        text: "Zaman benim mülkümdür; sürdüğüm tarla zamandır.",
        author: "Johann Wolfgang von Goethe",
    },
    Quote {
        text: "Zaman en çok arzuladığımız, ama en kötü kullandığımız şeydir.",
        author: "William Penn",
    },
    Quote {
        text: "Kimse aynı nehirde iki kez yıkanamaz; çünkü ne nehir aynı nehirdir ne de insan aynı insandır.",
        author: "Herakleitos",
    },
    Quote {
        text: "Günü yakala, yarına olabildiğince az güven.",
        author: "Horatius",
    },
    Quote {
        text: "Bir saat, insan ruhunun o tuhaf iklimine yerleştiğinde saatteki uzunluğunun elli ya da yüz katına uzayabilir.",
        author: "Virginia Woolf",
    },
    Quote {
        text: "Gülünü bu kadar önemli kılan, onun için harcadığın zamandır.",
        author: "Antoine de Saint-Exupéry",
    },
    Quote {
        text: "Zaman yaratılmış bir şeydir. \"Zamanım yok\" demek, \"istemiyorum\" demek gibidir.",
        author: "Lao Tzu",
    },
    Quote {
        text: "Hayat zaten kısayken, zamanı umursamazca harcayarak onu daha da kısaltırız.",
        author: "Victor Hugo",
    },
    Quote {
        text: "Bir kez doğarız ve ikinci kez doğamayız; oysa yarına hükmedemeyen sen, sevinci erteliyorsun.",
        author: "Epikuros",
    },
];

pub fn quote_for(locale: Locale, index: usize) -> Quote {
    let table = match locale {
        Locale::En => &EN_QUOTES,
        Locale::Ru => &RU_QUOTES,
        Locale::ZhCn => &ZH_CN_QUOTES,
        Locale::ZhTw => &ZH_TW_QUOTES,
        Locale::De => &DE_QUOTES,
        Locale::Es => &ES_QUOTES,
        Locale::Fr => &FR_QUOTES,
        Locale::PtBr => &PT_BR_QUOTES,
        Locale::Ja => &JA_QUOTES,
        Locale::Ko => &KO_QUOTES,
        Locale::Pl => &PL_QUOTES,
        Locale::It => &IT_QUOTES,
        Locale::Tr => &TR_QUOTES,
    };
    table[index % QUOTE_COUNT]
}

pub fn default_index_for_date(date: NaiveDate) -> usize {
    (date.ordinal0() as usize) % QUOTE_COUNT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_quotes_are_populated_across_locales() {
        assert_eq!(QUOTE_COUNT, 24);
        for index in 0..QUOTE_COUNT {
            for locale in Locale::available() {
                let q = quote_for(locale, index);
                assert!(!q.text.trim().is_empty(), "empty text at {index} for {locale:?}");
                assert!(!q.author.trim().is_empty(), "empty author at {index} for {locale:?}");
            }
        }
        // Index wraps cleanly beyond QUOTE_COUNT.
        assert_eq!(quote_for(Locale::En, 0), quote_for(Locale::En, QUOTE_COUNT));
        assert_eq!(quote_for(Locale::Ru, 14), quote_for(Locale::Ru, 14 + QUOTE_COUNT * 3));
    }

    #[test]
    fn default_index_uses_ordinal0_modulo_len() {
        let jan1 = NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid date");
        let jan2 = NaiveDate::from_ymd_opt(2026, 1, 2).expect("valid date");
        let nov23 = NaiveDate::from_ymd_opt(2026, 11, 23).expect("valid date");
        assert_eq!(default_index_for_date(jan1), 0);
        assert_eq!(default_index_for_date(jan2), 1);
        assert_eq!(default_index_for_date(nov23), (nov23.ordinal0() as usize) % QUOTE_COUNT);
        assert_eq!(quote_for(Locale::En, default_index_for_date(nov23)).author, "Bill Gates");
    }
}
