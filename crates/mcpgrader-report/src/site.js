(function () {
  var table = document.getElementById("board");
  if (!table || !table.tBodies.length) return;
  var body = table.tBodies[0];
  function value(row, i, numeric) {
    var cell = row.cells[i];
    var v = cell.getAttribute("data-v");
    if (v === null) v = cell.textContent;
    return numeric ? parseFloat(v) : v.toLowerCase();
  }
  function sort(header) {
    var i = header.cellIndex;
    var numeric = header.getAttribute("data-sort") === "num";
    var asc = header.getAttribute("aria-sort") !== "ascending";
    var rows = Array.prototype.slice.call(body.rows);
    rows.sort(function (a, b) {
      var x = value(a, i, numeric);
      var y = value(b, i, numeric);
      return (x < y ? -1 : x > y ? 1 : 0) * (asc ? 1 : -1);
    });
    rows.forEach(function (row) { body.appendChild(row); });
    Array.prototype.forEach.call(table.tHead.rows[0].cells, function (h) { h.removeAttribute("aria-sort"); });
    header.setAttribute("aria-sort", asc ? "ascending" : "descending");
  }
  Array.prototype.forEach.call(table.tHead.rows[0].cells, function (h) {
    var button = h.querySelector("button");
    if (button) button.addEventListener("click", function () { sort(h); });
  });
})();
