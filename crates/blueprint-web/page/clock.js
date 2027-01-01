// A time as a clock shows it: "0:07", "12:30.5", "1:02:03". A page whose app.js names clockText() has this part.
//
// What has begun but is not over does not count, so a time is never shown before it is there. The little that is added is for
// a time such as 0.3 s, which a computer keeps as slightly less.
function clockText(seconds, digits = 0) {
  const time = Math.floor(seconds * 10 ** digits + 1e-6) / 10 ** digits;
  const [hours, minutes] = [Math.floor(time / 3600), Math.floor(time / 60) % 60];
  const rest = (time % 60).toFixed(digits).padStart(digits ? 3 + digits : 2, '0');
  return hours ? `${hours}:${String(minutes).padStart(2, '0')}:${rest}` : `${minutes}:${rest}`;
}
