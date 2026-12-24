/** Semua token (warna, font, bayangan, lapisan) ada di `lib/ui/tailwind-preset.js`.
 *  @type {import('tailwindcss').Config} */
module.exports = {
  presets: [require('../../lib/ui/tailwind-preset.js')],
  content: [
    "./src/**/*.rs",
    "./index.html",
    "../../lib/ui/src/**/*.rs",
  ],
}
