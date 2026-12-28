# Flitfy

Trackpad bilan ovoz, ekran yorug'ligi, klaviatura chirog'i va tablarni boshqaradigan Mac va Windows dasturi.

| Papka | Nima |
|---|---|
| `core/` | Umumiy mantiq: sozlamalar va harakatni aniqlash (testlari bilan) |
| `app/` | Dastur (Tauri). `src/platform/mac.rs`, `win.rs` tizim qismlari, `ui/` oynalar |
| `site/` | Sayt, yig'ish kerak emas |
| `.github/workflows/build.yml` | Mac va Windows o'rnatuvchilarini yig'adi, saytni GitHub Pages'ga chiqaradi |

## Yig'ish

Rust va Node kerak. Har bir tizim o'zida yig'iladi:

```bash
cargo test -p flitfy-core
cd app && npx @tauri-apps/cli@2 build
```

GitHub'da: Settings, Pages, Source: GitHub Actions. Keyin `main`ga har bir push o'rnatuvchilar va saytni yangilaydi.

`site/pad.js` va `site/pad.css` `app/ui/` dagi fayllarning nusxasi.

## Yangilanishlar

- Har bir push oxirgi raqamni oshiradi (0.2.7 → 0.2.8). O'rnatilgan dasturlar buni sozlamalar oynasi yopiqligida o'zi o'rnatadi.
- Katta yangilanish uchun `app/tauri.conf.json` dagi `version` ning o'rta raqamini oshiring (0.2.0 → 0.3.0). Bunda dastur foydalanuvchidan so'raydi.
- Buning uchun repo'da `FLITFY_KEYS` nomli secret kerak (Settings, Secrets and variables, Actions). U yo'qolsa, eski nusxalar yangilanishni qabul qilmaydi, shuning uchun nusxasini saqlang va hech kimga bermang.

## Cheklovlar

- **Mac**: Accessibility ruxsati kerak. Barmoq joyi, ekran va klaviatura chirog'i Apple'ning yopiq (hujjatlanmagan) kutubxonalari orqali olinadi, shuning uchun App Store'ga qo'yib bo'lmaydi va yangi macOS chiqqanda tekshirish kerak.
- **Windows**: precision touchpad kerak. Klaviatura chirog'i faqat ayrim ASUS va Lenovo noutbuklarida. Administrator huquqi bilan ochilgan oyna oldinda turganda tugmalar ko'rinmaydi.
- **Ko'rsatkich**: Macda doim Mac'niki, Windowsda ovoz uchun Windowsniki chiqadi. Windowsda yorug'lik va klaviatura chirog'i uchun Flitfy'niki.
- O'rnatuvchilar Apple va Microsoft tomonidan tasdiqlanmagan: birinchi ochishda ogohlantirish chiqadi. Imzolash uchun Apple Developer hisobi va Windows sertifikati kerak.

## Linuxda sinash

`cargo run -p flitfy` tizim o'rniga soxta qurilma ishlatadi, buyruqlar standart kirishdan: `mods 2`, `touch 0.9 0.5`, `lift`, `mods 0`.
