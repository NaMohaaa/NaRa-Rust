"use strict";
// Texts and plural forms are those of NaRa (Arabic.json). The forms follow Intl.PluralRules: one, two, few, many, other.
const ARABIC = {
  "All apps": "كل التطبيقات",
  "Search apps": "البحث في التطبيقات",
  "Nothing found for “{0}”": "لم يُعثر على شيء باسم «{0}»",
  "The first things": "الأساسيات",
  "Talk": "المحادثة والتواصل",
  "Games": "الألعاب",
  "Music and video": "الموسيقى والفيديو",
  "Work and study": "العمل والدراسة",
  "Make and design": "التصميم والإبداع",
  "Handy tools": "أدوات مفيدة",
  "Build": "البرمجة"
};
const COUNTS = {
  en: { one: "1 app", other: "{0} apps" },
  ar: {"one":"تطبيق واحد","two":"تطبيقان","few":"{0} تطبيقات","many":"{0} تطبيقًا","other":"{0} تطبيق"},
};

let language = window.LANGUAGE === "ar" ? "ar" : "en";
let apps = [];
let section = "";
const $ = (id) => document.getElementById(id);
const t = (text, value) => ((language === "ar" && ARABIC[text]) || text).replace("{0}", () => value);
const count = (n) => { const forms = COUNTS[language]; return (forms[new Intl.PluralRules(language).select(n)] ?? forms.other).replace("{0}", n); };

function tile(app) {
  const image = Object.assign(document.createElement("img"), { src: `apps/${encodeURIComponent(app.id)}.png?${app.number}`, alt: "" });
  const name = Object.assign(document.createElement("span"), { textContent: app.name, dir: "auto" });
  const button = Object.assign(document.createElement("button"), { type: "button", title: app.name });
  button.append(image, name);
  const item = document.createElement("li");
  item.append(button);
  return item;
}

function showApps() {
  const wanted = $("search").value.trim().toLowerCase();
  const shown = apps.filter((a) => (!section || a.section === section) && a.name.toLowerCase().includes(wanted));
  $("apps").replaceChildren(...shown.map(tile));
  $("status").textContent = shown.length || !wanted ? count(shown.length) : t("Nothing found for “{0}”", wanted);
}

function show() {
  document.documentElement.lang = language;
  document.documentElement.dir = language === "ar" ? "rtl" : "ltr";
  document.querySelector("h1").textContent = t(section || "All apps");
  $("search").placeholder = t("Search apps");
  $("search").setAttribute("aria-label", t("Search apps"));
  $("language").textContent = language === "ar" ? "English" : "العربية";
  $("language").lang = language === "ar" ? "en" : "ar";
  const names = ["", ...new Set(SHELF_ORDER.filter((s) => apps.some((a) => a.section === s)))];
  $("sections").replaceChildren(...names.map((name) => {
    const button = Object.assign(document.createElement("button"), { type: "button", textContent: t(name || "All apps") });
    if (name === section) button.setAttribute("aria-current", "page");
    button.addEventListener("click", () => { section = name; show(); $("sections").querySelector("[aria-current]").focus(); });
    return button;
  }));
  showApps();
}
const SHELF_ORDER = ["The first things","Talk","Games","Music and video","Work and study","Make and design","Handy tools","Build"];

$("search").addEventListener("input", showApps);
$("language").addEventListener("click", () => { language = language === "ar" ? "en" : "ar"; show(); });
window.__TAURI_INTERNALS__.invoke("list_apps").then(
  (list) => { apps = list; show(); },
  (error) => { $("status").textContent = String(error); },
);
