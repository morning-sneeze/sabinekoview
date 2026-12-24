(function () {
  // もう一方の言語へのリンクは、公開したページでだけ出す。
  document.querySelector(".other").hidden = !location.protocol.startsWith("http");

  // 配色を選ぶ欄。選んだものはブラウザーが覚える（覚えられない環境では、その間だけ使う）。
  var theme = document.querySelector(".theme");
  var select = theme.querySelector("select");
  theme.hidden = false;
  select.value = document.documentElement.dataset.theme || "";
  select.addEventListener("change", function () {
    if (select.value) document.documentElement.dataset.theme = select.value;
    else delete document.documentElement.dataset.theme;
    try { localStorage.setItem("help-theme", select.value); } catch (e) {}
  });

  // タブのアイコンは、見出しの絵と同じものを使う。
  var icon = document.createElement("link");
  icon.rel = "icon";
  icon.href = document.querySelector(".icon").src;
  document.head.append(icon);

  // 狭い画面では、目次を畳んでおき、選んだら閉じる。
  var toc = document.querySelector("nav details");
  var narrow = matchMedia("(max-width: 56rem)");
  function fold() { toc.open = !narrow.matches; }
  narrow.addEventListener("change", fold);
  fold();
  toc.addEventListener("click", function (e) {
    if (narrow.matches && e.target.closest("a")) toc.open = false;
  });

  // 今読んでいる所を、目次で示す。小さい見出しは、その章にいる間だけ並べる。
  document.documentElement.classList.add("js");
  var links = Array.from(toc.querySelectorAll("a"));
  var heads = links.map(function (a) { return document.getElementById(a.hash.slice(1)); });
  var current = -1, waiting = false;
  function follow() {
    waiting = false;
    var i = 0;
    while (i + 1 < heads.length && heads[i + 1].getBoundingClientRect().top < 120) i++;
    var end = scrollY + innerHeight >= document.documentElement.scrollHeight - 2;
    var target = heads.findIndex(function (h) { return "#" + h.id === location.hash; });
    // ページの終わりでは、上まで動かせない見出しがある。
    if (end && target > i) i = target;
    if (i === current) return;
    if (current >= 0) {
      links[current].removeAttribute("aria-current");
      links[current].closest("details > ol > li").classList.remove("here");
    }
    current = i;
    links[i].setAttribute("aria-current", "true");
    links[i].closest("details > ol > li").classList.add("here");
    // 目次の見えていない所にあれば、目次だけを動かす。
    var nav = document.querySelector("nav");
    var a = links[i].getBoundingClientRect(), n = nav.getBoundingClientRect();
    if (a.top < n.top + 40 || a.bottom > n.bottom - 40) {
      nav.scrollTop += a.top - n.top - n.height / 2;
    }
  }
  function later() {
    if (!waiting) requestAnimationFrame(follow);
    waiting = true;
  }
  addEventListener("scroll", later, { passive: true });
  addEventListener("resize", later);
  addEventListener("hashchange", later);
  follow();
})();
