// For the tests of a page that calls outlinePeaks(): its checks() calls this.
function checkOutline() {
  const peaks = outlinePeaks([-0.1, 0.2, -0.3, 0.4, 0, 0.5, -0.6, 0], 100);
  const shown = [[0, 400, 2], [0, 400, 1], [100, 300, 2], [0, 100, 2]].map((part) => [...peaks(...part)].map((x) => +x.toFixed(1)).join(' ')).join(', ');
  check('no peak of a sound is lost in its picture', shown === '-0.3 0.4 -0.6 0.5, -0.6 0.5, -0.3 0.4 0 0.5, -0.1 0.2 -0.1 0.2', shown);
}
