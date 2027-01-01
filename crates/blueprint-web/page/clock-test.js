// For the tests of a page that calls clockText(): its checks() calls this.
function checkClock() {
  const shown = [[0], [7.9], [59.999], [60], [750.5, 1], [0.3, 1], [59.96, 1], [3599.9], [3600], [4503], [3723.25, 2]].map((time) => clockText(...time)).join(' ');
  check('a time is never ahead, and has hours from the first hour on', shown === '0:00 0:07 0:59 1:00 12:30.5 0:00.3 0:59.9 59:59 1:00:00 1:15:03 1:02:03.25', shown);
}
