# Hızır: açık kaynak indirme yöneticisi

[English](README.md) · Türkçe · [Proje sayfası](https://eatalay.dev/projects/hizir)

![Hızır ana pencere](docs/screenshots/main.png)

Windows, macOS ve Linux için hızlı ve hafif bir indirme yöneticisi. Dosyayı paralel bağlantılarla
parça parça indirir, kaldığı yerden devam eder, hız sınırı ve kuyruk takvimi destekler,
tarayıcı eklentisiyle indirmeleri yakalar.

- **Çekirdek:** Rust + tokio + reqwest. Parçalar diske doğrudan kendi konumlarına yazılır
  (önceden ayrılmış dosya, birleştirme adımı yok).
- **Arayüz:** Tauri 2 + Svelte 5. Açık/koyu tema, Türkçe/İngilizce.
- **Durum:** SQLite (WAL). Toplu kontrol noktaları sayesinde çökme sonrası veri kaybı olmaz.

## İndir

Kurulum dosyaları **[Releases](https://github.com/emrahatalay/hizir/releases/latest)** sayfasında:
Windows (`-windows-x64-setup.exe`), macOS Apple Silicon (`-macos-arm64.dmg`), macOS Intel
(`-macos-x64.dmg`), Linux (`.AppImage`, `.deb`, `.rpm`) ve tarayıcı eklentisi (`hizir-extension-chrome-*.zip`, `hizir-extension-firefox-*.zip`).
Paketler henüz imzalı değil: macOS "hasarlı" derse
`xattr -dr com.apple.quarantine /Applications/Hızır.app`, Windows SmartScreen'de
*Ek bilgi → Yine de çalıştır*. Ayarlar'daki **Oturum açılınca Hızır'ı başlat** seçeneğiyle uygulama
açılışta tepside başlar.

## Kurulum (geliştirme)

Gerekenler: Rust 1.90+, [Bun](https://bun.sh), platformun Tauri ön koşulları
(Linux: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev`).

```bash
cd app && bun install
```

```bash
bun tauri dev
```

Sık kullanılan komutlar:

| Komut | Ne yapar |
|---|---|
| `cargo test --workspace` | Rust birim ve uçtan uca testleri (yerel Range sunucusuna karşı) |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint |
| `bun run check` / `lint` / `test` (app içinde) | Svelte tip denetimi, ESLint + Prettier, vitest |
| `bun run bundle:app` (app içinde) | Native host'u da içeren `.app` / kurulum paketi |
| `cargo test -p hizir-core --features ts` | Rust tiplerinden TypeScript tanımlarını yeniden üretir (`app/src/lib/api/bindings`) |
| `cargo run --release -p hizir-cli -- get <url> -c 8` | Arayüzsüz indirme (benchmark, hata ayıklama) |

Arayüz tarayıcıda da geliştirilebilir: `bun run dev` Tauri dışında açıldığında sahte bir IPC
katmanı (`app/src/dev/mock.ts`) devreye girer, örnek indirmeler ve canlı ilerleme gösterir.
Bu katman yalnızca geliştirme derlemesine girer.

## Mimari

```
 extension/ (MV3) ──native messaging──▶ hizir-native-host ──127.0.0.1 + token──┐
                                                                               ▼
            ┌──────────── app/src-tauri (composition root) ─────────────────────────┐
            │ komutlar, olaylar, tepsi, pencere yaşam döngüsü, IPC, bağımlılık kurulumu │
            └──────┬─────────────────────────────────────┬──────────────────────────┘
                   ▼                                     ▼
   ┌──────────────────────────────┐ uygular  ┌──────────────────────────────────┐
   │ hizir-infra                  │────────▶ │ hizir-core                        │
   │ HttpFetcher, SqliteStore,    │          │ domain/ saf modeller, durum makinesi│
   │ PositionalFile, TokenBucket, │          │ ports/  trait'ler                  │
   │ SystemClock, StandardDigests │          │ app/    Engine, planlayıcı, kuyruk │
   └──────────────────────────────┘          └──────────────────────────────────┘
        hizir-cli ──▶ core + infra            tests/ (hizir-testkit) ──▶ core + infra
```

Bağımlılıklar hep içe doğrudur: `hizir-core` hiçbir I/O kütüphanesi bilmez, adaptörler
`Arc<dyn Port>` olarak verilir. Arayüz Atomic Design ile katmanlıdır
(`atoms → molecules → organisms → templates → pages`). Ayrıntılı tasarım: [docs/PLAN.md](docs/PLAN.md),
ölçümler: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

### Bir indirmenin yolu

1. `probe`: boyut, Range desteği, ETag/Last-Modified, dosya adı. Aynı içeriği sunmayan aynalar elenir.
2. Dosya tam boyutta önceden ayrılır, boş alan kontrol edilir.
3. İşçiler (worker) segment tablosundan aralık alır. Biten işçi en büyük kalan aralığı ikiye böler
   (en az 1 MiB, 64 KiB hizalı). Bağlantı sayısı uyarlamalı: 4 ile başlar, hız arttıkça +2,
   429/503 gelince yarıya iner.
4. Tek bir yazıcı görevi parçaları `pwrite` ile yerine yazar. 250 ms'lik merkezi tick ilerlemeyi
   toplu yayınlar; ~1,5 sn'de bir kontrol noktası tek transaction'da yazılır (önce fsync).
5. İstenirse SHA-256/MD5 akış sırasında doğrulanır.

## Yeni bir protokol eklemek

Motor protokol bilmez, yalnızca `Fetcher` portunu kullanır (`crates/core/src/ports/fetcher.rs`):

```rust
#[async_trait]
pub trait Fetcher: Send + Sync {
    fn supports(&self, url: &Url) -> bool;
    async fn probe(&self, request: &SourceRequest) -> Result<RemoteMeta, FetchError>;
    async fn fetch(&self, request: &SourceRequest, range: Option<ByteRange>,
                   validator: Option<&Validator>) -> Result<ByteStream, FetchError>;
}
```

1. `crates/infra/src/` altına adaptörü yaz (örn. `ftp.rs`, `FtpFetcher`). Sözleşme:
   `range` verildiğinde en fazla o kadar bayt üret; sunucu aralığı desteklemiyorsa
   `FetchError::Unsupported` dön; kaynak değiştiyse `SourceChanged`, kısıtlamada `Throttled`.
   Range desteği yoksa `RemoteMeta::accepts_ranges = false` dön, motor tek bağlantıya düşer.
2. `app/src-tauri/src/composition.rs` ve `crates/cli` içinde kaydet:
   `FetcherRegistry::default().register(Arc::new(FtpFetcher::new()?)).register(http)`.
   İlk eşleşen kazanır, özel olanı önce kaydet.
3. `tests/src/lib.rs` örnek alınarak yerel bir test sunucusu ekle ve `tests/tests/engine.rs`
   senaryolarını (çok parçalı, kopma, devam) yeni şema için çalıştır.

Motor, kuyruk, depolama ve arayüzde değişiklik gerekmez.

## Tarayıcı eklentisi

`extension/` tek bir MV3 eklentisidir; hem Chromium tabanlı tarayıcılarda (Chrome, Edge, Brave,
Vivaldi, Arc) hem Gecko tabanlılarda (Firefox 128+, Zen, LibreWolf…) olduğu gibi yüklenir (her
tarayıcı diğerinin iznine uyarı verir). Mağazaya yüklenecek ayrı kopyaları
`bun extension/build.mjs` üretir: `dist/extension/chrome` ve `dist/extension/firefox`.

**Chromium:** `chrome://extensions` → Geliştirici modu → **Paketlenmemiş öğe yükle** → `extension/`.
Manifestteki `key` sayesinde kimlik sabittir: `njkdkdnhfapbopeapdcakklgdbpcdnfn`.

**Firefox / Zen:** `about:debugging#/runtime/this-firefox` → **Geçici Eklenti Yükle** →
`extension/manifest.json`. Geçici eklentiler tarayıcı kapanınca kalkar. Kalıcı kurulum için eklentinin
Mozilla tarafından imzalanması gerekir (AMO'da "unlisted" olarak, ücretsiz). Eklenti kimliği
`hizir@hizir.app`. Firefox, MV3'te site erişimini isteğe bağlı sayar: çerezlerin uygulamaya
aktarılması için `about:addons` → Hızır → İzinler'den "Tüm sitelerdeki verilerinize erişim"i
açın (araç çubuğu simgesine tıklayarak yakalamayı yeniden açtığınızda da sorulur). İzin olmadan
indirmeler yine yakalanır, yalnızca çerez gönderilmez.

**Native host kaydı:** Uygulama, yanında `hizir-native-host` varsa (paketlenmiş sürümde vardır) her
açılışta kurulu tarayıcılara `app.hizir.native` kaydını yazar. Chromium için `allowed_origins`,
Gecko için `allowed_extensions` içeren iki ayrı manifest kullanılır. Firefox ve Zen, macOS'ta
`~/Library/Application Support/Mozilla/NativeMessagingHosts/`, Linux'ta `~/.mozilla/native-messaging-hosts/`,
Windows'ta `HKCU\Software\Mozilla\NativeMessagingHosts` kaydını okur. Elle: `hizir-native-host --install`,
kaldırmak için `--uninstall`.

Eklenti indirmeleri çerez, referrer ve user-agent ile birlikte uygulamaya gönderir. Firefox/Zen'de
indirme, yanıt başlıklarından (`Content-Disposition: attachment` ya da arşiv, kurulum dosyası gibi
tarayıcının göstermediği türler) tanınıp tarayıcı başlatmadan durdurulur; tarayıcının indirme
paneli hiç açılmaz. Chromium'da MV3 buna izin vermediği için indirme başladıktan hemen sonra iptal
edilir, yakalama açıkken indirme balonu gizlenir (`downloads.ui`). Manifest yüklenirken Chromium
`webRequestBlocking`, Firefox `downloads.ui` için uyarı gösterir; ikisi de tanımadığını yok sayar. Uygulama kapalıysa native host onu arka planda (`--hidden`) başlatır. Uygulamaya
ulaşılamazsa ya da ayarlarda yakalama kapalıysa indirme tarayıcıda yeniden başlatılır. Gizli
pencerelerdeki indirmelere dokunulmaz. Bağlantılarda sağ tık menüsünde **Hızır ile indir** vardır,
araç çubuğu simgesi yakalamayı açıp kapatır.

### Bilgi ve ilerleme pencereleri

IDM'deki gibi, tarayıcıdan gelen bir indirme başlamadan önce **Dosya indirme bilgisi** penceresi
açılır: adres, sunucu, boyut, sürdürülebilirlik (paralel bağlantı desteği), dosya adı ve kayıt
klasörü. Ad ve klasör değiştirilebilir; **İndirmeyi başlat**, **Sonra indir** (duraklatılmış
ekler) ya da **Vazgeç**. İndirme başlayınca ayrı bir **ilerleme penceresi** açılır (boyut,
indirilen, hız, kalan süre, bağlantı; duraklat/sürdür/iptal, bitince dosyayı aç). Listede bir
satıra çift tıklamak da bu pencereyi açar. Pencerede Windows 11 kopyalama penceresi gibi geniş
bir **hız grafiği** vardır: tamamlanan kısım boyanır, hızın ilerleme boyunca değişimi çizilir.
**Daha az ayrıntı** pencereyi küçültür (ad, yüzde, hız, kalan süre ve ince çubuk); seçim bir
sonraki pencere için hatırlanır. İkisi de Ayarlar → Ağ bölümünden kapatılabilir.

Ayrıntılı görünümde IDM'deki gibi **bağlantı çubuğu** (her bağlantının indirdiği bölüm ve eksik
parçalar) ve **Bağlantıları göster** ile bağlantı tablosu (durum, indirilen, deneme) vardır.
**Hız sınırı** sekmesi yalnızca bu indirmeyi sınırlar; **Bitince** sekmesi dosyayı açma, klasörde
gösterme, ses çalma ya da bilgisayarı kapatma seçer (yalnızca bu çalışma için).

### Ana pencere

- **Tablo görünümü** (IDM gibi sütunlar: ad, boyut, durum, kalan süre, hız, eklenme tarihi;
  sütun sırala, genişlik ve görünürlük hatırlanır) ya da kart görünümü. Çoklu seçim
  (Shift/Cmd), sağ tık menüsü, klavye kısayolları (Delete, Enter, Space, Cmd+A).
- **Kenar çubuğu:** durum (tümü/bitmemiş/bitmiş), kategoriler (yerleşik ve kullanıcının
  tanımladıkları: uzantı ya da site ile, kendi klasörüyle) ve kuyruklar; her birinde sayı.
- **Araç çubuğu:** ekle, site tara, sürdür, duraklat, tümünü durdur, kaldır, bitenleri temizle,
  zamanlayıcı, ayarlar, arama.
- **Sürükle bırak:** bir bağlantıyı pencereye bırakmak ekleme penceresini açar; biten dosyalar
  listeden Finder'a/masaüstüne sürüklenebilir.
- **Kuyruklar ve zamanlayıcı:** ana kuyruğa ek olarak istenen kadar kuyruk; her birinin eşzamanlı
  indirme sayısı ve haftanın günlerine göre zaman aralığı var.
- **Saatlik kota:** Ayarlar'da saatte en fazla kaç MB indirileceği; dolunca indirmeler saat
  bitene kadar 1 KB/sn'ye düşer, kenar çubuğunda kalan miktar görünür.
- **Site girişleri:** site başına kullanıcı adı ve parola (HTTP Basic), alt alan adlarına da
  uygulanır.
- **Virüs taraması:** her biten dosyada kullanıcının seçtiği program (`{file}` yer tutuculu
  parametrelerle) çalışır; sıfır dışı çıkış kodunda bildirim gösterilir.

### Tümünü indir ve site tarayıcı

Sayfada sağ tık → **Hızır ile tüm bağlantıları indir** (seçim varsa **seçili bağlantıları**)
sayfadaki bağlantıları, resim ve video kaynaklarını uygulamaya gönderir. Sayfada bağlantı içeren
bir alan seçilince yanında **Hızır ile N bağlantıyı indir** düğmesi de çıkar. Uygulamada açılan
pencerede bağlantılar türe göre süzülür, aranır, seçilir; klasör ve kuyruk seçilip indirilir.
Çerezler site başına aktarılır.

**Site tara** (araç çubuğu) bir başlangıç sayfasından bağlantıları izler: derinlik (0–5), en
fazla sayfa (500'e kadar), dosya türleri (`zip pdf` gibi) ve yalnızca aynı sitedeki sayfalar.
Bulunan dosyalar aynı seçim penceresinde açılır.

### Video ve ses indirme

Sayfada bir `<video>` ya da `<audio>` oynatılınca üzerinde **Hızır ile indir** düğmesi çıkar.
Tıklayınca kalite listesi açılır; seçilen kalite doğrudan uygulamada başlar.

- **Düz dosyalar** (`.mp4`, `.webm`, `.mp3`…): eklentinin gördüğü adresler listelenir, seçilen
  dosya normal indirme olarak eklenir.
- **HLS (`.m3u8`) ve DASH (`.mpd`):** uygulama manifesti okuyup kaliteleri çıkarır. Segmentler tek
  bir sanal dosya gibi indirilir (`hls+https://…`, `dash+https://…`); her segmentin boyutu
  önceden öğrenildiği için motor bunu da paralel bağlantılarla, duraklat/sürdür destekli indirir.
  MPEG-TS akışları ve ayrı ses izleri sonunda `ffmpeg -c copy` ile MP4'e taşınır (yeniden
  kodlama yok, saniyeler sürer).
- **YouTube:** oynatıcının üzerindeki düğme sayfa adresini uygulamaya gönderir. `yt-dlp` yalnızca
  format listesini ve doğrudan adresleri verir; indirmeyi Hızır'ın kendi motoru çok bağlantıyla
  yapar, video ve ses izleri `ffmpeg` ile birleştirilir. Her yükseklik için tek seçenek sunulur
  (aynı yükseklikte MP4/H.264 önceliklidir) ve en sonda "Yalnızca ses" (M4A) vardır.

Gerekenler sistemden kullanılır, uygulamaya gömülmez:

```bash
brew install yt-dlp ffmpeg
```

(Linux'ta paket yöneticisi, Windows'ta `winget install yt-dlp ffmpeg`.) Uygulama `PATH`'e ek
olarak `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin` ve `~/.local/bin` klasörlerine de bakar;
sonradan kurulan araç yeniden başlatmadan bulunur. `ffmpeg` yoksa birleştirme gerektiren
kaliteler listede "ffmpeg gerekli" diye pasif görünür; tek parçalı olanlar yine indirilebilir.

DRM'li içerik (Widevine/FairPlay, şifreli HLS anahtarları, DASH `ContentProtection`) ve canlı
yayınlar desteklenmez. YouTube'un kullanım koşulları izinsiz indirmeyi yasaklar; indirdiğiniz
içeriğin kullanım sorumluluğu size aittir.

Güvenlik: uygulama yalnızca `127.0.0.1` üzerinde, rastgele bir portta dinler. Her istek, uygulama
veri klasöründeki yalnızca sahibinin okuyabildiği `ipc.json` dosyasındaki 256 bitlik token'ı taşımak
zorundadır.

## Bellek ölçümü

Hedef: arka planda ≤20 MB, pencere açıkken ≤80 MB (uygulama süreci). macOS'ta RSS paylaşılan
framework sayfalarını da saydığı için Activity Monitor'deki "Bellek" sütununa karşılık gelen
`phys_footprint` kullanılır:

```bash
cd app && bun tauri build --no-bundle && cd ..
```

```bash
./target/release/hizir-desktop --hidden &
```

```bash
sleep 8 && footprint -p $(pgrep -x hizir-desktop) | grep Footprint
```

`--hidden` olmadan başlatıp pencere açıkken aynı ölçüm yapılır. WebKit'in ayrı süreçleri
(`com.apple.WebKit.WebContent`, `.GPU`, `.Networking`) ayrıca listelenir. Pencere kapatıldığında
WebView yok edilir (gizlenmez). Linux'ta `smem -P hizir` (PSS),
Windows'ta Görev Yöneticisi'nin "Bellek (özel çalışma kümesi)" sütunu kullanılır.

Son ölçüm (macOS, Apple Silicon, release): arka planda **16 MB**, pencere açıkken uygulama süreci
**39 MB** (+ WebKit süreçleri ~112 MB).

## Lisans

[MIT](LICENSE)
