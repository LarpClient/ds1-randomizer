// Treść strony: pojawianie się paneli, pasek postępu i losowanie bossów.
// Działa niezależnie od sceny 3D.
document.documentElement.classList.add("js");

const seen = new IntersectionObserver(
  (entries) => entries.forEach((e) => e.isIntersecting && e.target.classList.add("seen")),
  { threshold: 0.15 },
);
document.querySelectorAll(".panel").forEach((p) => seen.observe(p));

const bar = document.querySelector(".progress i");
const progress = () => {
  const max = document.documentElement.scrollHeight - innerHeight;
  bar.style.transform = `scaleX(${max > 0 ? scrollY / max : 0})`;
};
addEventListener("scroll", progress, { passive: true });
progress();

// Angielski siedzi w atrybutach data-en, polski jest w treści.
const texts = [...document.querySelectorAll("[data-en]")].map((el) => ({ el, pl: el.innerHTML }));
const toggle = document.getElementById("lang");
const setLanguage = (en) => {
  texts.forEach(({ el, pl }) => (el.innerHTML = en ? el.dataset.en : pl));
  document.documentElement.lang = en ? "en" : "pl";
  document.title = en ? "Larp Randomizer for Dark Souls Remastered" : "Larp Randomizer do Dark Souls Remastered";
  toggle.textContent = en ? "PL" : "EN";
};
let saved = null;
try {
  saved = localStorage.getItem("lang");
} catch {}
let english = saved ? saved === "en" : !navigator.language.startsWith("pl");
setLanguage(english);
toggle.addEventListener("click", () => {
  english = !english;
  setLanguage(english);
  try {
    localStorage.setItem("lang", english ? "en" : "pl");
  } catch {}
});

const BOSSES = [
  "Asylum Demon", "Taurus Demon", "Capra Demon", "Bell Gargoyle", "Gaping Dragon", "Quelaag", "Sif",
  "Iron Golem", "Ornstein", "Smough", "Gwyndolin", "Priscilla", "Pinwheel", "Nito", "Seath",
  "Demon Firesage", "Centipede Demon", "Stray Demon", "Artorias", "Manus", "Kalameet", "Gwyn",
];

document.getElementById("roll").addEventListener("click", (event) => {
  const button = event.currentTarget;
  const slots = [...document.querySelectorAll("#rolls dd")];
  const picks = [...BOSSES].sort(() => Math.random() - 0.5).slice(0, slots.length);
  button.disabled = true;
  slots.forEach((slot, i) => {
    slot.classList.add("spin");
    const spin = setInterval(() => (slot.textContent = BOSSES[Math.floor(Math.random() * BOSSES.length)]), 60);
    setTimeout(() => {
      clearInterval(spin);
      slot.textContent = picks[i];
      slot.classList.remove("spin");
      if (i === slots.length - 1) button.disabled = false;
    }, 500 + i * 280);
  });
});
