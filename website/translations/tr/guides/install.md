# Agora’yı kurma ve açma

Sıfırdan başlayıp tek bilgisayarda Agora penceresini açmak yaklaşık beş dakika sürer. macOS’ta Terminal’i, Linux’ta herhangi bir terminali, Windows’ta PowerShell’i kullanabilirsiniz. Agora’yı kendi kullanıcı hesabınızdan kurun. Temel bir Linux kurulumunda önce gerekli araçları yüklemek için yönetici yetkisi gerekebilir.

**Masaüstü uygulamasını mı kullanıyorsunuz?** [Masaüstü uygulamasını bağlarken](#connect-the-desktop-app) **Bu adresten al** seçeneğini kullanın veya `agora hub ca` çıktısındaki sertifikayı yapıştırın. Bağlanmadan önce uygulamadaki parmak izini Agora’nın çalıştığı makinedeki `agora hub fingerprint` çıktısıyla karşılaştırın.

## 1. Programı kurun

**Linux için ön koşullar.** Aşağıdaki komut kurulum betiğini indirmek için `curl`, imzayı doğrulamak için `ssh-keygen` (OpenSSH 8.1 veya sonrası) kullanır. Temel bir Debian veya Ubuntu kurulumunda bu araçlar yoksa önce ilgili paketleri yükleyin.

```sh
sudo apt update
sudo apt install ca-certificates curl openssh-client
```

Sistemi root terminalinden yönetiyorsanız iki paket komutunu da `sudo` olmadan çalıştırın. Ardından Agora’yı kurmak için kendi hesabınıza geçin.

**Linux ve macOS:**
```
curl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh | sh
```
**Windows (PowerShell):**
```powershell
& ([scriptblock]::Create((Invoke-RestMethod https://raw.githubusercontent.com/ersinkoc/Agora/main/install.ps1)))
```

Aşağıdaki örnek Linux'tan gelmektedir. Versiyonunuz ve klasörünüz farklı olabilir.
```
Downloading agora X.Y.Z for x86_64-unknown-linux-gnu
Checksum and release signature verified
Installed /home/you/.local/bin/agora (Agora X.Y.Z)
Added /home/you/.local/bin to PATH in /home/you/.profile
Next: run 'agora' to set this machine up (it asks whether to start agora when you log in).
Open a new terminal (or run: export PATH="/home/you/.local/bin:$PATH") to use agora.
```
`Added ... to PATH` satırlarında adı geçen başlangıç dosyaları kabuğunuza bağlıdır. macOS'de Zsh ile birlikte `~/.zshrc` ve `~/.profile`'ü içerirler. Bash ile hat, sahip olduğunuz `~/.bash_profile`, `~/.bash_login` ve `~/.profile`'ün ilkine de girer, çünkü bir giriş terminali sadece bunu okur. Bir dosya yazılamazsa, yükleyici kendinizi eklemek için satırı gösterir. Windows'de varsayılan klasör `%LOCALAPPDATA%\Programs\agora`'dir. `agora.exe`, kullanıcı profilinizin içinde `PATH`'de zaten bulunuyorsa, yükleyici yerinde kopyalayan güncellemeleri günceller. `-Dir` veya `AGORA_INSTALL_DIR` farklı bir klasör seçer. Yeni bir PowerShell penceresi açtıktan sonra, hangi kopyanın `(Get-Command agora.exe).Source` ile çalıştığını kontrol edin. Yükleyici, herhangi bir şeyi değiştirmeden önce indirmenin sağlama toplamı'unu ve sürüm imzasını kontrol eder. Zaten çalışan bir Agora’yı asla durdurmaz.

Eğer Windows kurucu programı **Bu komutu çalıştırarak Agora’yı açın** mesajını görüntülerse, alttaki tüm satırı PowerShell'e kopyalayın, `&` ve çift tırnakları da dahil edin. Bu, kurucu programın klasörü kullanıcı `PATH`'ine ekleyememesi durumunda da çalışır. Yeni terminalde kısa komutu `agora` olarak kullanmak isterseniz, o klasörü kullanıcı `PATH`'ine eklemelisiniz.

**Yeni bir terminal açın** sonrasında `PATH` değişikliği yapılır. Mevcut Bash veya Zsh terminalinde varsayılan kurulum klasörüyle kalma istiyorsanız, `agora` çalıştırmadan önce `export PATH="$HOME/.local/bin:$PATH"` komutunu çalıştırın. Eger terminal hâlâ `agora`'yi bulamıyorsa, sisteminiz için adımları izleyin.

- **Linux veya macOS** — Kullanmak istediğiniz terminalde installer tarafından terminalde yazılan `export PATH=...` komutunu çalıştırın.
- **Windows (PowerShell)** — Varsayılan kurulumu `& "$env:LOCALAPPDATA\Programs\agora\agora.exe" --version` ile kontrol edin. Eğer kurutma sırasında farklı bir yol yazıldıysa, bu yolu çift tırnak içinde kullanın. `agora.exe` içeren klasörü kullanıcı `PATH`'ine ekleyin, ardından yeni bir terminal açın.

Windows PowerShell 5.1, çıkışını bir dosyaya yönlendirdiğinde örtük harfleri bozabilir. `agora --help > help.txt` komutu bu durumu yaparsa, tekrar komutu çalıştırmadan önce o PowerShell oturumunda `[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)` komutunu çalıştırın. Bu, PowerShell'in programın çıktısını UTF-8 olarak okumasını sağlar.

### PowerShell’de ayarları bulma

Bu rehberlerde `~/.agora` programın ev dizini olarak kabul edilir. Bu oturumda komutun kullanacağı klasörü bulmak için PowerShell'de aşağıdaki komutu çalıştırın. Yerel hizmetin aynı hesap ve ortamını kullanın.

```powershell
$agoraHome = if ($env:AGORA_HOME) {
    $env:AGORA_HOME
} elseif ($env:HOME) {
    Join-Path $env:HOME '.agora'
} else {
    Join-Path $env:USERPROFILE '.agora'
}
$agoraHome
```

Makine ayarları `machine.toml` dosyasında yer alır. Varsayılan yerel politika `data\policy` içinde, varsayılan hub politikası ise `hub\hub-policy.toml` dosyasında bulunur. Özel `--data` veya `--hub-dir` parametreleri ilgili klasörü değiştirir. Bir native komutta tam yol kullanın, özellikle Windows PowerShell 5.1'de. Örneğin, `Join-Path $agoraHome 'hub\ca.pem'` varsayılan public sertifika yolu verir. PowerShell'de, Dosya Gezgini `%LOCALAPPDATA%` adını çağırırken `$env:LOCALAPPDATA` yazın.

## 2. Bu makineyi yapılandırın

Bir ayrı çalışma ağacına sahip olursanız, makinede ajan çalıştırılan yerde `git --version` komutunun bir sürümü yazdığını kontrol edin. macOS'da bu kontrol, Apple'ın komut satırı araçlarını kurma seçeneğini sunabilir. Gerekirse, `xcode-select --install` komutunu çalıştırın ve [Apple'nin talimatlarını](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) izleyin. Agora kendisi bu teklifi açmaz ve araçlar kurulduktan sonra yeniden başlatılmadan Git'i kullanır. Ayrıca, ayrı bir çalışma ağacına ihtiyaç duymadan, basit bir klasörde bir ajan başlatabilirsiniz.

Eğer Git çalışmayı kaybederse, yerel hizmet beş dakika bekler ve ardından arka planda değişiklik kontrolü yapar. Bir ajan başlatıldığında, daha erken bir kontrol yapılır. Bekleme sırasında hâlâ değişiklik isteyebilirsiniz.

Eğer zaten Git içinde bir proje ve en az bir commit varsa, terminalinizde bu projeyi açın böylece agent başlatıldığında **Bilinen klasörler** altında görünür. Ayrıca herhangi bir klasörden çalıştırabilir ve daha sonra işlevsel bir klasör seçebilirsiniz. Yazın:
```
agora
```
İlk kez, şu soruyu sormakta:
```
Welcome to Agora. What should this machine do?
1) Start Agora here: your agents run on this machine and you open them from here
2) Just this machine, alone
3) Join an Agora that runs on another machine
Type 1, 2 or 3 and press Enter:
```
`1` yazın ve Enter'a basın. Sonra iki soru:

- `Let other machines of yours connect? [y/N]`: bu şimdilik tek bilgisayarınızsa Enter'a (hayır) basın. Yanıtla `y` Yakında ağınıza başka bir bilgisayar eklerseniz; daha sonra da değiştirebilirsiniz (bkz. [Bir makine ekle](add-a-machine.md)).
- `Bring agents back by themselves after a restart? [Y/n]`: Girmek (evet) çoğu insan için doğrudur.

`Saved in /home/you/.agora/machine.toml.`, `Starting the Agora service…` ve `Starting the local service…` yazıyor. ve son bir soru sorar (Systemd ile Windows, macOS ve Linux’ta):

- `Start Agora when you log in? [Y/n]`: Gir (evet) her girişte Agora’yı başlatır, sadece sizin için ve ne kaydettiğini söyler. `n`'e her seferinde `agora` ile kendiniz başlatmak için cevap verin (`agora service install` daha sonra ayarlar). Oturumunuz oturum açma hizmeti kaydedemiyorsa, Agora hala çalışıyor. Bir sonraki oturumunuzdan sonra `agora` ile başlatın veya kullanıcı servis yöneticinize erişim sağlayan bir oturumdan `agora service install`'ü çalıştırın.

Bir masaüstü bilgisayarda, tarayıcı penceresi zaten giriş yapılmış olarak açılır.

SSH oturumu veya ekran olmadan Linux üzerindeyken, `agora` komutu terminal arayüzünü açar. `q` tuşuna basarak çıkabilirsiniz ve Agora’nın çalışmasını devam ettirin. `agora web` komutunu çalıştırarak tarayıcı giriş adresini alabilirsiniz. Bu adres sadece bir kez kullanılır ve 10 dakika sonra sona erer. Agora çalıştırılan makinede `https://localhost:7443/` adresi tarayıcıda açılır. Başka bir cihazdan pencereyi açmak istiyorsanız, [Telefon veya başka bir şehirden Agora’ya erişin](remote-hub.md)'e bakın.

**Windows:** Agora ilk kez ağınızda dinlerken, Windows Güvenlik Duvarı sadece bir kez sorar. Özel ağlarda onaylayınız, aksi halde diğer makineniz bu servise erişemez.

Eğer "terminalin işinden ayrılamadı" mesajını görürseniz, Agora'dan dışarıda Windows Terminal veya ayrı bir PowerShell penceresinden `agora`'yı başlatın; bu şekilde orijinal terminalin kapatılması hizmetleri durdurmayacaktır.

## 3. Pencereye ilk bakış

1. **Tarayıcı sertifika hakkında uyarı verir.** Agora kendi sertifikasını oluşturdu, tarayıcı henüz bilmiyor. Sadece `https://localhost` adresi için, bu bilgisayarda `agora` açtı veya yazdı olan adresi geçin. Diğer cihazlardan erişim için [Telefon veya başka bir şehirden Agora’ya erişin](remote-hub.md) adımı izleyin.
2. **"Agora’nın adresini doğrulayın" görürseniz**, bu bilgisayarda bir terminalde `agora hub fingerprint` komutunu çalıştırın. Karta yazılan CA imzasını karşılaştırın. Sadece eşleşirse **Onayla** seçin. Makineleriniz, Agora’nın adresi değişirse yeniden bulmak için onaylı adresi kullanır. Agora’yı sadece bu bilgisayarda dinlemeye ayarladıysanız, pencere doğrudan Ana sayfaya açılabilir. Agora’nın CA'sını sisteminizde güvenilir sertifikalar listesine eklemeyin.
3. **Ana sayfa**, "Makineleriniz hazır. İlk ajanı başlatın." diyor. **Ajan başlat** ve **Makine ekle** ile. Sol alttaki satırda yeşil noktayla "1 makine çevrimiçi" yazıyor. Bilgisayarınızı görmek için onu seçin veya soldaki çubukta **Makineler**.

Offline manuel için **Ayarlar** → **Hakkında ve güncellemeler** → **Bu sürümün kılavuzunu aç** seçeneğine tıklayın. Açılış sayfasında `manual-<version>.zip` dosyasını indirin, çıkarın ve `index.html` dosyasını açın. Türkçe sayfalar için **Türkçe** seçeneğini seçin veya doğrudan `tr/index.html` dosyasını açın. Komut satırı konusu metni İngilizce olarak verilmiştir.

Sonraki: [Bir ajan başlatın](add-an-agent.md).

## Masaüstü uygulaması (isteğe bağlı)

Pencere aynı zamanda kendi uygulaması olarak da sunulur ve bir tarayıcı sekmesi olmadan. 0.3.61 sürümünden itibaren her sürüm, `agora` programının yanında [sürüm sayfasında](https://github.com/ersinkoc/Agora/releases) kurulum dosyalarını içerir:

| Sistem | Dosya | Kur |
| --- | --- | --- |
| Linux | `agora-desktop-linux-x86_64.AppImage` | `~/.local/bin` ya da `~/Applications` içine koyun ve çalışır hâle getirin (`chmod +x`). WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) gerekli olur |
| Linux (Debian, Ubuntu) | `agora-desktop-linux-amd64.deb` | `sudo apt install ./agora-desktop-linux-amd64.deb` ( `agora-desktop` ve menü girişi yükler) |
| macOS | `agora-desktop-macos-arm64.dmg` | Aç ve Agora’yı Uygulamalar'a sürükleyin |
| Windows | `agora-desktop-windows-x64.setup.exe` | Çalıştırın; sadece sizin için kurulur, yönetici yetkisi yoktur |

**Install betiği ile.** betik program yanında bu sistem için uygulamayı yükler, herhangi bir değişiklik yapmadan önce aynı şekilde kontrol (onun `.sha256`, serbest bırakma imzası, 0.3.63 sürümün imzalı masaüstü manifestosundan, bu sürüm için her bir yükleyicinin boyutunu ve SHA-256'yı adlandırır ve macOS ve Windows'de sürümün sürümü olduğunu belirtir. [sisteminiz için komut yükleme](#1-install-the-program)'ü kullanın.

Programı yalnızca kurmak için, Linux veya macOS kurucusuna `--no-desktop` parametresini geçin. PowerShell'de adım 1'deki komutun sonuna `-NoDesktop` ekleyin. `install.ps1` dosyasını yerel olarak kaydettiyse, `& .\install.ps1 -NoDesktop` kullanın. Uygulamayı istemek için `--desktop` (`-Desktop` olarak Windows'ta) kullanın. Mac'te kurucunun çıktısını kontrol edin, bile başarılı olursa. Intel Mac'ler sadece programı alır. Apple silicon cihazlarında, hedefe yerleştirilen uygulama çalışıyorsa, kurucu programı günceller ve uygulamayı değiştirmez. Uygulamayı kapatın ve kurucu tarafından yazılan komutu çalıştırın. Diskte uygulama yer alamazsa, kurucu programı kurar, eski bir uygulamayı korur ve bunu belirtir. Bu seçeneklerden sadece birini seçin.

Linux'de (x86_64) betik çalıştırılabilir AppImage'ı programın yanına koyar. `agora desktop` komutu, başka bir yere yükleseniz bile `~/.local/bin` ve `~/Applications`'te AppImages'ı arar. `.deb`'i yüklemek root gerektirir ve ayrı bir adımdır. Apple silikonlu bir Mac'te, `Agora.app`'i disk görüntüsünden `/Applications`'ye kopyalar, aksi takdirde `~/Applications`'e yazabilirsiniz. Windows'de kurulumu sadece sizin için sessizce çalıştırır (`%LOCALAPPDATA%\Agora`, masaüstü kısayolu da). Uygulama dışarıda bırakılır, bir satırda neden `install.sh` kök olarak çalıştığında (Linux, macOS), Linux olmayan bir makinede grafiksel oturum (`DISPLAY` yok, `WAYLAND_DISPLAY` yok ve masaüstü ortamı kurulu değil: SSH üzerinden ulaştığınız bir sunucu; SSH üzerinde ulaştığınız bir masaüstü bilgisayarı hala alır), 0.3.61'den daha eski bir sürüm için ve yükleyicileri henüz yayınlanmamış bir sürüm için (Windows’ta de, kök ve grafik oturum açma vakasının olmadığı yerlerde). Sürümde yükleyicisi olmayan bir sistem (Linux on Arm, Intel'li bir Mac) programı tek başına alır. Windows'de, yükleyici çalışan bir uygulamayı algılarsa, `-Desktop` ile bile uygulamayı uyarır ve bırakır. Bırak ve tekrar dene. Linux'de çalışan AppImage, dosyayı kapatılana kadar saklar ve bir sonraki başlangıç yenisini kullanır.

**El ile (Linux shell).** Her dosya, `.sha256` ve bir yayıncı imzası (`.sig`) ile birlikte bulunur. Kurmadan önce bunları kontrol edin, çünkü `agora update` komutu uygulamayı güncellerken bunları kontrol eder: `sha256sum -c agora-desktop-….sha256`, ardından [docs/security/release-key.pub](../security/release-key.pub) adresinden release anahtarı, `allowed_signers` dosyasında `agora-release <key>` formatında olacak şekilde: `ssh-keygen -Y verify -f allowed_signers -I agora-release -n file -s FILE.sig < FILE`.

PowerShell, yukarıdaki `< FILE` girdi yönlendirmesini desteklemiyor. Windows'ta, doğrulanan indirme için adım 1'de PowerShell kurucusunu kullanın. Kurulum programını çalıştırmadan önce bu programı kontrol eder. Çalışan bir masaüstü uygulamasını önce kapatın, aksi halde betik o uygulamayı yerinde bırakır.

Yükleme dosyaları hâlâ Apple veya Microsoft kod imzası ile imzalanmamıştır. Bu nedenle macOS, bir tarayıcıdan indirilen bir diske yazılan uygulamayı ilk kez açtığınızda bloklar: mesajı kapatın, **Sistem Ayarları > Gizlilik & Güvenlik**'e gidin, Agora’ya yanındaki **Her Yerde Aç** seçeneğini seçin ve onaylayın. (macOS 14 ve eski sürümlerde sağ tıklayıp > Aç aynı işi yapar.) Yükleme betiği yayınlamanın imzasını kendi kontrolüyle kontrol eder ve böyle bir işaret bırakmaz, bu yüzden yüklediği uygulama bu nedenle bloklanmaz. Windows SmartScreen, daha fazla bilgi > Her yere aç seçeneğini sunar.

### Masaüstü uygulamasını bağlama

1. **Agora'nıza bağlan**'de, **Agora'nızın adresi**'yi portuyla girin, örneğin `192.168.2.111:7443`. `agora desktop` zaten doğru adres ve sertifikayı doldurduysa, 3. adıma gidin.
2. **Bu adresten al** seçin. Uygulama sertifikayı alamazsa, Agora çalıştırıldığı makinede `agora hub ca` komutunu çalıştırın. Tam çıktıyı, ilk ve son satırlarını da dahil ederek **CA sertifikası** alanına yapıştırın.
3. Agora'nız çalıştığı makinede `agora hub fingerprint` komutunu çalıştırın. Uygulamada gösterilen tam SHA-256 parmak iziyle karşılaştırın. Eşleşmezse, durup adres ve sertifikayı kontrol edin. Kaydedilmiş bir sertifikada değişiklik varsa, onay almadan önce yeni parmak izini doğrulayın.
4. Sadece parmak izlerinin eşleştiği zaman, **Parmak izleri eşleşiyor** gösteriliyorsa onu işaretleyin ve **Bağlan** seçin.

Özel sertifika'yı bulmak için hub makinesinde `agora hub ca path` komutunu çalıştırın. Varsayılan dosya `~/.agora/hub/ca.pem`'dir (birleştirilmiş makine, `~/.agora/link/ca.pem`'de kopyasını korur). `AGORA_HOME` ortam değişkeni tanımlanmışsa, `~/.agora` yerine bu klasörü kullanın. Özel bir hub klasörü istiyorsanız, yukarıdaki her hub komutuna `--hub-dir DIR` parametresini geçerek, `machine.toml` dosyasında belirtilen `hub_dir` adlı klasörü kullanın. Hub makinesinde `ca.key` özel anahtarı koruyun.

### Masaüstü uygulamasını güncelleme

Uygulama ayrı ayrı güncellenir. `agora update` komut satırı programını günceller ve uygulamayı etkilemez. Sistem için kurulum dosyası sunulan bir sürümü bulursa, uygulama eskiyse ya da sürümler karşılaştırılamazsa, bağlantı verir. Apple silicon cihazlarında `/Applications/Agora.app` dizinini kontrol eder, ardından `~/Applications/Agora.app` dizinini kontrol eder ve `Contents/Info.plist` dosyasından sürümü okur. Eğer iki kopya da varsa, hangisini açtığınızı kontrol edin. Windows'ta programın sürüm kaynaklarını okur, Linux'ta ise `Agora_0.3.61_amd64.AppImage` gibi oluşturulmuş AppImage adı ile ya da kurulmuş `.deb` dosyasından sürümü okur. Açıklama dosyasının `agora-desktop-linux-x86_64.AppImage` adı sürüm içermez; bu yüzden `agora update`, imzalı kurulum dosyalarının manifest'ını okur (`agora-desktop-manifest.json`, 0.3.63'den): imzası doğrulandığında ve giriş adı bu dosyanın boyutu ve SHA-256 değerine tam olarak eşitse, uygulama bu sürümde olup bağlantı vermez. Dosya sadece okunur, çalışmaz. Herhangi başka bir dosya ya da manifest'ı olmayan bir sürüm, önceki gibi "bu sürümden eskiyse" bağlantısı verilir.

## Güncelleme ve yeniden başlatma

**Yayınların nereden geldiğini gösterir.** `agora update`, bir hub'un kendi yeni sürümleri kontrol etmesi ve kurulum betiklerinin `github.com/agorawing/agora` adresindeki yayınları önce araştırdığı, ardından `github.com/ersinkoc/Agora` adresindeki yayınları kontrol etmesi: `agora update` ve hub'un kontrolü, sürümü en yeni olanı belirteni seçer; kurulum betikleri ise imzası anahtarla doğrulanan en yeni yayınları alır (imza doğrulaması yapılamayan kurulumlar, `ssh-keygen` ile olmayan veya `--unsigned` ile yapılmış olanlar, ilk adresi cevaplayanı alır). Anahtarın kabul etmediği bir adres, geçilir ve her seferinde `agora update` bu adresi isimler. Yayınları henüz yayınlamamış olan (repo'nun oraya taşınmadan önceki yeni adres) başka bir adres tarafından sunulduğunda, hiçbir şey söylemeden geçilir; eğer hiçbiri sunmuyorsa, her adres isimlendirilir. Eğer repo yeni bir adres üzerine taşınmışsa, daha önce oluşturduğunuz klon, eski uzak adresini korur: GitHub eski adresi iletilir ve Agora taşınmadan önce ve sonra yapılan klonları tek bir proje olarak değerlendirir. Başka bir adresi (kendi yansıması) kullanmak istiyorsanız, `AGORA_RELEASE_URL`'ü bu adresle ayarlayın ya da veri klasöründe (`~/.agora`) `release-url` adlı bir dosyada tek satırda yazın; bu satırda birden fazla adres sırayla denenebilir. Bir çalıştırma için `agora update --release-url ADDRESS` aynı işi yapar ve kurulum betikleri `--base-url ADDRESS` (Windows: `-BaseUrl`) alır. Adresler `/releases/download` ile biter (scriptler ayrıca `/releases`'i kabul eder). Her durumda, release anahtarı imzalamayan hiçbir şey kurulmaz. `agora doctor` hangisinin kullanıldığını gösterir. Güncelleme ve hub, farklı bir anahtarı veya yoluna yönlendirme yapar. Yapılandırılmış adres HTTPS ile başlıyorsa, her yönlendirme de HTTPS ile olmalıdır. Aşırı belirtilmiş HTTP aynası HTTP ya da HTTPS kullanabilir. Her ikisi de yerel bir dosyaya yönlendirilemez. `--release-url file:///…` ile adlandırılan yerel release klasörü, dosyaları doğrudan okur ve yönlendirme izlemeyi bırakır. Kurulum scriptleri sadece HTTPS üzerinden dosyalarını alır, yönlendirme sonrası da bu şekilde ve en fazla beş yönlendirme izler: HTTPS olmayan bir adres ya da altıncı yönlendirme reddedilir ve adresin kullanıcı ya da sorgu parametreleri olmadan adlandırılır.

Hub makinede önce `agora update` komutunu çalıştırın, sonra her bağlı makinede bu komutu çalıştırın. Ekran uygulamasını yukarıdaki betik veya kurucu dosyası kullanarak ayrı olarak güncelleyin.

Tarayıcı güvenliği seçeneği ve terminal bağlantı panelleri için her iki tarafta 0.3.77 veya sonrası kullanılmalıdır.

Programın ikinci adı, `wing` olup, bunun yanında kurulmuş durumdadır: Linux ve macOS'ta `agora`'ya bir bağlantı, Windows'ta ise `wing.exe` dosyası. `wing run` komutu `agora wing run`'a eşittir ve herhangi bir komut her ikisinde de aynı şekilde çalışır.

- Yükleme programı, o klasörde ya da PATH'de başka bir `wing` adlı programın olmadığını belirler ve asla birini değiştirmez; bunu söyler ve `agora` aynı şekilde çalışır. `agora update` komutu, kendi terminalinizde çalıştığında aynı kurala uygundur; yeni bir sürüm yüklenmesi gerekmediğinde de (0.3.100'den itibaren; 0.3.99'dan sonra sadece güncelleme ile yapılır). 0.3.99'dan eski bir sürümü çalışan bir güncelleme, bu işlemi yapmaz: bu durumda `agora update` komutunu tekrar girin. 0.3.99'dan eski bir sürümü olan bir yayınlamayı dışlar, bu adı bilmiyor; yükleme programı hiçbir şey yapmaz.
- Windows'ta `wing.exe` dosyası `agora.exe`'in bir sert bağlantısıdır veya bir kopyasıdır. 0.3.99 veya sonrası sürümlerde yapılan güncellemeler bu dosyayı yeniler. Daha eski programlar bu dosyayı değiştirmez. 0.3.99 veya sonrası sürümlerde yerel hizmet ilk başlarken, `agora.exe`'in bir kopyasını bir güncellemede ayırt edilmiş şekilde tuttuğu durumda, eski bir `wing.exe` dosyasını da yenileyebilir. Eğer bir kilitleme dosyası ya da antivirüs yazılımı yenilemeyi engellerse, sonraki başlangıçta tekrar denecektir. Eğer `agora update` ya da `agora doctor` komutu eski bir kopyayı bildirirse, bu dosyanın Agora’ya ait olduğunu doğruladıktan sonra silinip tekrar kurulumu yapmadan önce kontrol edin.
- Windows'ta `wing` tarafından başlatılan hizmetler `agora.exe` olarak çalışır, bu nedenle güvenlik duvarı tek bir uygulama olarak bunu görür. Sadece el ile girilen `wing hub run` ve `wing node run` komutları `wing.exe` olarak çalışır ve Windows Güvenlik Duvarı bununla ilgili ayrı ayrı soru sormayabilir: orada `agora` yazın.
- İkinci isimden önceki bir sürümü geri alındığında, `wing run` o sürümün kullanım hatası verir: `agora` yazın. Windows'ta `wing.exe.old` dosyası oraya kalmaya devam edebilir; bu dosyayı silmeniz gerekir.
- `wing` olarak başladığında, bu dosya bu programla (aynı baytla) aynı olduğunda sadece yanındaki `agora` üzerinde işlem yapar; başka bir programın orada bulunan `agora` asla güncellenmez.

Komut satırı güncelleme, `~/.agora/update-work` (veya `$AGORA_HOME/update-work`) altındaki bir özel klasöre indirilir. Eğer güncelleme işlemi yarısından sonra durdurulursa, `agora update` komutunu tekrar çalıştırmak, tamamlanmamış indirme işlemlerini temizler. Başka bir güncelleme işlemi klasörü tutuyorsa, bu işlem tamamlanana kadar beklenmelidir. `--check` ile yapılan kontrol, klasörü etkilemez. Veri klasörü mevcut değilse ya da yazılamıyorsa, komut bu çalıştırma için geçici bir klasör kullanabilir. Sistem geçici klasöründe eski indirme dosyalarını aramaz.

**Linux ve macOS üzerinde birçok ajan ile.** Yeniden başlatıldıktan sonra `agora status` komutunu çalıştırarak hangi sürümün çalıştığını kontrol edin. 0.3.94'den itibaren her yeni hub, bekleme, düğüm ve keeper, kendi açık dosya sınırını 10.240 ya da sistem harici sınırına yükseltmeye çalışır, hangisi düşükse. Daha yüksek bir sınır, orijinal değerinde kalır. Bu değişiklik shell'in sınırını etkilemez. Windows, bu adımı atlar. Bir eski keeper, `agora down` ve `agora` komutlarıyla devam edebilir ve eski sınırıyla çalışabilir. Eğer bu hâlâ başlatmaları engellerse, işlerinizi kaydedin ve bu makinede **tüm ajanları ve Agora terminalini kapatma** imkânı olana kadar bekleyin. Sonra `agora down --agents` komutunu çalıştırın. Başarılı olursa, `agora` komutunu çalıştırın. Sonraki ihtiyaç duyulan keeper, yeni birini başlatabilir. Giriş kaydınız korunur. Otomatik devam etme açık olduğunda, kaydedilmiş konuşmaya sahip ajanlar kendi başına döner, ancak diğer ajanları yeniden başlatmak ve terminali el ile yeniden açmak zorundadır. Eğer keeper cevap vermezse, komut kendisi ajanları sonlandırır ve emin olamadığı durumları belirtir. Aynı konuşmada bir gün içinde geri dönen bir ajan, okunmamış mesajlarını alır; yeni bir konuşmada başlatılan bir ajan bu mesajları alamaz ve gönderenlere bu mesajların silindiği bildirilir.

### Önizleme sürümleri

Bazı sürümler ilk olarak `vX.Y.Z-preview.N` etiketli ön sürüm olarak gelir. Aynı sürüm anahtarı ile imzalanır, ancak GitHub bunları en son sürüm olarak değil, ön sürüm olarak listeler. Bu nedenle kurulum betikleri, bir sürüm belirtmeden `agora update` komutu ve bir hub'un kendi yeni sürümler için kontrolü, bunları otomatik olarak seçmez.

- **Bir makine, el ile.** Versiyonu isimlendirin: `agora update --version X.Y.Z-preview.1`, ya da `install.sh --version X.Y.Z-preview.1`.
- **Hub'dan izin verilen makineler.** Hub'da önizleme görünümünü korumak için `agora hub releases add X.Y.Z-preview.1 --channel preview` komutunu kullanın. Politika dosyasında `update.channel = preview` yazan bir makine bu önizlemeyi alır ve `update.auto = preview` ise kendisi tarafından uygular. Kararlı kanalda (varsayılan) bulunan bir makine her zaman önizleme sunulmaz ve önizleme uygulanmaz.
- **Önceki sürüme dönme.** Kararlı sürümü numarasıyla kurun (`agora update --version X.Y.Z`). `update.channel` değerini yeniden `stable` yapın veya satırı kaldırın. Önce ajanlarınızın mesajlarını okumasını bekleyin. 0.3.99 ve daha eski sürümlerde rol değişikliği veya görev devri bildiriminden sonraki okunmamış mesajlar kaybolur. Aynı anda birden çok kart taşıyan akışı önce durdurun veya tek karta düşmesini bekleyin. 0.3.111 ve daha eski sürümlerde böyle bir akış çalışıyor görünür ancak görev vermez ve uyarı göstermez. Makinenin yerel panosunda bir akışta en az iki görev varsa yeni sürümü tekrar kurana kadar o pano okunamaz.
  İkinci koruyucunun yönettiği ajanlar çalışmaya devam eder. `agora update` değişiklik yapmadan önce bu durumu bildirir. 0.3.101 bu ajanların terminallerini açamaz ve o sürümde `agora down --agents` onları durdurmaz. Yeniden erişmek için yeni sürümü tekrar kurun veya geri dönmeden önce `agora down --agents` ile tüm ajanları sonlandırın. Hub makinesinde 0.3.100 veya daha eski bir sürüme dönüş için veritabanı yedeği gerekmez. Ancak bu sürümlerde kaldırılan cihazın oturumu, siz ayrıca kapatana kadar açık kalır.

0.3.77 sürümünde ilk başlarken, hub, tam tarihini okur. Temiz bir kapanışta ve kullanım sırasında, yaklaşık her saatte veya her 50.000 olayda, veritabanının yanında `*.replay.*` dosyalarında durumun özel bir kopyasını kaydeder. Sonraki başlarken bu kopyayı yükleyip sadece daha sonra gerçekleşen olayları okuyabilir. Kopya eksik ya da kullanılamazsa, hub yeniden tüm tarihleri okur. Düzenli veritabanı yedeklerinizi koruyun. Bu kopya başlangıç hızını artırır ancak bir yedekle değiştirilemez.

## Linux’ta imzalı güncellemeleri yönetici yetkisiyle kurma

Bir Linux makinesinde çalıştırın, bu makinenin giriş hizmetleri zaten `/usr/libexec/agora-step/agora` adresinde AppArmor kök kopyasını kullanıyorsa. Komutları düğümün giriş hesabından çalıştırın böylece kurulum, doğru UID'yi kaydedebilir. Kök güncelleyici içeren bir sürüm kullanın.

1. Açık bir dizine release binary'sini, `.sig` ve `.sha256` dosyalarını, `agora-manifest.json` ve `agora-manifest.json.sig` dosyalarını koyun. Dizin ve üst dizinlerin diğer yetkisiz hesaplar tarafından yazma erişimlerini kapatın. `release_dir`'i bu mutlak yolu, `pin`'i yayınlanan [release anahtarı](../security/release-key.pub) olarak ayarlayın. Arm üzerinde, `asset`'i `agora-aarch64-unknown-linux-gnu` olarak ayarlayın.

   ```sh
   release_dir=/absolute/path/to/release-files
   pin=/absolute/path/to/Agora/docs/security/release-key.pub
   asset=agora-x86_64-unknown-linux-gnu
   cd "$release_dir"
   sha256sum -c "$asset.sha256"
   ssh-keygen -Y verify -f "$pin" -I agora-release -n file -s "$asset.sig" < "$asset"
   ssh-keygen -Y verify -f "$pin" -I agora-release -n agora-release-manifest -s agora-manifest.json.sig < agora-manifest.json
   ```

2. Tüm üç kontrolün geçmesi sonrasında, doğrulanan kök kopyasını kurun ve aynı dosyalarla setup'ı çalıştırın.

   ```sh
   sudo install -o root -g root -m 0755 "$asset" /usr/libexec/agora-step/agora
   sudo /usr/libexec/agora-step/agora root-step setup "$(id -u)" "$release_dir"
   ```

   İşlemi kontrol eder, imzalı manifest, yüklü kök kopyasıyla eşleşiyor mu, kök sahibi güven pinini yazıp systemd birimlerini kurar. Kararlı kanal varsayılan olarak ayarlanır. `"$release_dir"` sonrasında `preview` eklenerek imzalı önizleme sürümü oluşturulur. Hesap ve kanal, kurulum sırasında sabit kalır.

3. Kurulumun kurulmadığı (dry run) durumunda, giriş yapan kullanıcıya ait aynı beş dosyayı inbox'a kopyalayın. Hazır işaretini eksik bırakın böylece izleyici bir güncelleme uygulamaz. `verify` komutunu çalıştırın ve kök sahibi kopyasında zaten kurulmuş olarak işaretlenmiş sürümün bildiğini doğrulayın.

   ```sh
   cp -- "$asset" "$asset.sig" "$asset.sha256" agora-manifest.json agora-manifest.json.sig /var/lib/agora-root-update/inbox/
   sudo /usr/libexec/agora-step/agora root-step verify
   systemctl is-active agora-root-step.path
   ```

Denetim, geçici bir staging kullanır ve kurulan ikili dosya ve yeniden başlatma durumu korunur. Güncelleştiriciler, doğrulanan yer değiştirme sonrası çalışan düğüm ve bekleme durumlarını kendi kullanıcı yöneticileri aracılığıyla yeniden başlatır. Eğer bu yönetici mevcut değilse, yeniden başlatma beklenir ve başlangıçta veya başka bir gönderim güncelleyiciyi uyandırdığında tekrar denenebilir. Pencere ve güncelleme komutu, kök kopya yeni sürümü çalıştırana kadar yöneticinin adımı göstermeye devam eder.

Kurulum sonrası, normal olarak imzalı bir `agora update` komutu, bu güncelleyici için doğrulanan yayın dosyalarını sıraya koyar. Agora klasörü altında çalışırken giriş hizmetleri çalışır. Başka bir klasörde (örneğin bir testin scratch klasörü) çalıştırılan bir güncelleme, güncelleyiciyi yalnız bırakır, giriş hizmetlerinin çalıştığı klasörü isimlendirir ve el ile yapılan adımları gösterir. Bu klasörün kaydından okunamaması durumunda, güncelleme ve `agora doctor` komutu bunu belirtir; bunları tekrar kurmak için `agora service install` komutunu kullanın. `agora doctor` komutunu çalıştırarak, güncelleyici son olarak tamamladığı sürümü, yerine koyuluyor ya da yeniden başlatılıyor olup olmadığını, ya da güncelleyici yayın uygulayamadığı nedeni hakkında bilgi alabilirsiniz. Posta kutusu hesabınız için kullanılamıyorsa, güncelleme hâlâ giriş hesabı programını kurar ve el ile yapılan yönetici adımı gösterir. Eğer bir gönderi zaten işleniyor ise, güncelleyiciyi bitirince bekleyin. Bitirildiğinde ya da engellenen gönderiyi düzelttikten sonra, imzalı yayınla `agora update --version VERSION` komutunu çalıştırarak tekrar sıraya koyun.

İzleyici, bir başlangıç sınırına sahiptir. Tekrarlı gönderimler izleyiciyi başarısız duruma getirirse, bir yönetici bunu `sudo systemctl reset-failed agora-root-step.path agora-root-step.service` ile temizleyip tekrar `sudo systemctl start agora-root-step.path` ile başlatabilir. İzleyici ayrıca kök kullanıcıya dosya izleyici kalmamışsa "Too many open files" hatası verir, örneğin çok sayıda kapsayıcı içeren bir makinede. Bu durumda bir release sıraya girer: `agora update`, `agora status` ve `agora doctor` bunu belirtir. `sudo systemctl start agora-root-step.service` ile kurulur, `fs.inotify.max_user_instances` (çok sistemde 128) artırılır ve izleyici başlatılır.

Eğer yardımcı ajan onarım gerekirse, el ile root adımı hâlâ işler. Açılış imzasını ve kontrol toplamını doğrulayın, sonra `agora update` tarafından yazılan `sudo install` satırını kullanın ve düğümü ve bekleme girişini yeniden başlatın. El ile değiştirildikten sonra, kurulum için birlikte tutulan imzalı dosyaları oluşturun, sonra yönetici olarak güncelleyici tarafından kaydedilen sürüm kaydını yeniden uyumlaştırın:

```sh
sudo /usr/libexec/agora-step/agora root-step repair /absolute/path/to/release-files
```

Onarım, kurulan programın yapılandırılmış pin, kanal ve Linux hedefi altında doğrulanan bir sürümle eşleşmesi gerekir. Sürüm, kaydedilen sürümten en azından aynı ya da daha yeni olmalıdır. Eğer kurulan program hâlâ bir beklenen işlem için her iki tarafında eşleşiyorsa, güncelleyici işlemi tamamlatır. Eğer bir yönetici farklı imzalı bir sürümle onu değiştirdiyse, kurulan sürüm beklenen sürümten daha yeni olduğunda onarım, beklenen işlemi temizler.

### Önceki bir sürüme dönme

1. İki sistem birimi de durdurun ve devre dışı bırakın. Kaydedilen sürüm kaydını koruyun.

   ```sh
   sudo systemctl disable --now agora-root-step.path agora-root-step.service
   ```

2. Eski sürümün kontrol sum'ünü ve iki imzasını yukarıdaki adımda belirtildiği gibi doğrulayın. O doğrulanan sürümün dizinine göre binary'ini kurun ve çalışan giriş hizmetlerini yeniden başlatın.

   ```sh
   sudo install -o root -g root -m 0755 "$asset" /usr/libexec/agora-step/agora
   systemctl --user try-restart 'agora-node[.]service' 'agora-standby[.]service'
   ```

3. Otomatik güncellemeleri devam ettirmek için, kaydedilen sürüm tabanına uyan ve imzalı bir sürümü doğrulayın ve el ile kurun. Giriş hizmetlerini yeniden başlatın, ardından `release_dir` değişkenini bu sürümün mutlak dizinine yönlendirin.

   ```sh
   sudo /usr/libexec/agora-step/agora root-step repair "$release_dir"
   sudo systemctl enable agora-root-step.service
   sudo systemctl enable --now agora-root-step.path
   ```

   Eğer bir bekleyen işlem hâlâ varsa ve program, bu işlem tarafından kaydedilen ikisi arasında biriyle eşleşiyorsa, her iki birimi de yeniden etkinleştirin ve `sudo systemctl start agora-root-step.service` komutunu çalıştırın ki güncelleyici bu işlemi tamamlasın.

## Günlük kullanım

- `agora` arayüzünü tekrar açar ve durmuşsa Agora’yı başlatır.
- `agora status`, hangi hizmetlerin çalıştığını, sürümlerini ve adreslerini ve kaç ajanın çalıştığını gösterir.
- `agora down` bu makinede Agora’yı durdurur. Agora tarafından açık tutulan ajanların terminali devam eder ve sonraki `agora` çalıştırıldığında, bu makinede Windows'ta da dahil olmak üzere, önceki pencereye döner. `agora down --agents` komutunu kullanmadan önce, tüm ajanları sonlandırıp bu makinede tüm açık Agora terminallerini kapatmak için işlerinizi kaydetmeniz gerekir.
- **Agora’yı yeniden başlatmak** için, `agora --listen ADDRESS:PORT` ile adresi değiştirip ya da güncelledikten sonra `agora down` komutunu çalıştırın, ardından `agora` komutunu çalıştırın. Linux'ta giriş hizmeti ile birlikte çalışırken, hizmeti `systemctl --user restart agora-hub agora-node` ile yeniden başlatın. Eklediğiniz makinede sadece `agora-node` belirtin. Standby kopyasını tutan makinede ise `agora-standby` da belirtin. Yeniden başlatılan yerel hizmet, tutucu tarafından tutulan ajanlara tekrar bağlanır. Yeniden başlatmadan önce [konfined ajanların hangilerinin devam ettiğini](keep-confined-agents-running.md) kontrol edin. Ajan, tutucu (yani yeniden başlatma sırasında ajanları tutan küçük program) bu sürümüne veya daha yeni bir sürümüne aitse, kendisinden bildirdiği şeyleri (örneğin Claude Code'ın hook'ları) yeniden başlatma sırasında korur. Güncelleme sonrası başlatılan ajanlar, eski biriyle birlikte yeni bir tutucuya geçer ve bu yeni tutucu, son ajanını kendisiyle birlikte sona erer; bunun için hiçbir şey durdurulmaya gerek yoktur. Eski tutucuda bulunan ajan, ekranından okunan durumu gösterir ve tekrar başlatılana kadar bu durum devam eder. `agora down` ve `agora` komutlarını giriş hizmeti ile birlikte kullanırsanız, Agora son girişe kadar o hizmetten dışarıda çalışır.
- **Bilgisayar yeniden başlatıldığında, kapandığında veya oturum kapattığınızda**, Agora önce her ajan hakkında bildiklerini yazar ve ajanlar bilgisayarla durur. Agora’yın hiçbiri giriş yapana kadar (veya `agora` çalıştırana) tekrar çalışmaz. O zaman `Bring agents back by themselves after a restart?`'e evet cevabı verirseniz kendi konuşmalarına devam edebilecek ajanlar kendiliğinden geri dönerler; Kalanı ise pencerede bekleyip devam etsin. Düz terminaller geri gelmez: yenilerini başlatın. Bir ajanın ilkin ortasında ne olduğunu bitirin veya taahhüt edin ve yazdığınız şeyi gönderin: çalışan ve gönderilmeyen bir komut kaybolur. Windows'de Agora, ajanlardan önce sonun söylenmesini ister, böylece bilgisayar duran bir ajan bitmiş bir ajan için alınmaz.
- `agora doctor` her şeyi kontrol eder ve eksik olanları söyler. Bir şey yanlışsa buradan başlayın.
- `agora service status` komutunu çalıştırarak giriş sırasında başlatan ve şu an çalışan şeyler hakkında bilgi alabilirsiniz. Her kullanıcı için yerel hizmet, hub ve bekleme her biri kendi giriş girişimini içerir. Her girişim, [ayar klasörü](#find-your-settings-in-powershell) içinde birini başlatır. Windows'ta bu girişimler planlı görevlerdir. Çıkartmadan önce çıktının içinde belirtilen başka herhangi bir klasörü kontrol edin. Kendiniz Agora’yı başlatmak istiyorsanız, `agora service remove` komutunu sonra `agora` komutunu çalıştırın. Giriş sırasında bu klasörü başlatmak istiyorsanız, diğer klasörü başlatmaktan farklı olarak, `agora service remove` komutunu sonra `agora service install` komutunu çalıştırın. Bu, diğer klasörün giriş girişimini değiştirir.
- Hub makinesinde `agora password status` komutu, ekran şifresinin ayarlı olup olmadığını söyler.
- **Yeni sürümler.** Her 6 saatte Agora, GitHub'dan en son stabil sürümün imzalı dosya listesini okur ve imzasını kontrol eder (kendi programını indirmez). GitHub, bu işlem sırasında Agora’nın adresini görür. Bu özelliği kapmak için `hub-policy.toml` dosyasına `hub.releases.check = off` satırını ekleyin. Varsayılan yol `~/.agora/hub/hub-policy.toml`'dir. Hub'u `agora hub run --hub-dir DIR` komutuyla başlatırsanız, `DIR/hub-policy.toml` dosyasını kullanın.
- Tarayıcıyı kapatmak her şeyi değiştirmez: Agora ve ajanlarınız devam eder.

### Windows’ta programı taşıma

1. `(Get-Command agora.exe).Source`'i PowerShell'de çalıştırın. Yolu not edin ve `agora service status`'ü kontrol edin.
2. İşinizi kaydedin ve aşağıda belirtilen [adım 1](#remove-agora)'yi izleyin. Ayarlar klasörünü ve içindeki tüm içerikleri orada bırakın.
3. Yazma izini olan bir yeni klasör seçin, örneğin `$env:USERPROFILE\Tools`. Orada `agora.exe`'i taşıyın. `wing.exe`'i yalnızca Agora’ya aitse ve birlikte taşınması gerekiyorsa, aynı anda taşıyın.
4. Kullanıcı `PATH`'ına yeni klasörü ekleyin. Başka araçların kullanmadığı durumda eski klasörü sadece kaldırın. Yeni bir PowerShell penceresi açın ve `(Get-Command agora.exe).Source` komutunun yeni yolu gösterdiğini kontrol edin.
5. `agora`'yi çalıştırın. Bu makinede her girişte tüm ayarlar otomatik olarak başlatılmasını istiyorsanız, `agora service install` komutunu çalıştırın. Yine `agora service status` komutunu kontrol edin.

## Agora’yı kaldırma

Komut satırı uygulamasını kaldırmadan önce onu durdurun. Windows masaüstü uygulaması ayrı bir kurulumdur.

1. **Durdurun.** Çalışmalarınızı kaydedin. `agora service status` komutunu çalıştırın ve bu komut tarafından belirtilen her klasörü kontrol edin. Eğer başka bir klasör hâlâ girişte bu programı ihtiyaç duymuyorsa, burada durup hem o girdiyi hem de programı bırakın. Agora girişte başlatılıyorsa, `agora service remove` komutunu çalıştırın. Sonra `agora down --agents` komutunu çalıştırarak ajanları durdurun ve bu makinede terminalleri kapatın. Programı silmeden önce `agora status` komutunu kontrol edin.
2. **Programı silin.** Linux ve macOS'ta `~/.local/bin/agora` ve ikinci adı `~/.local/bin/wing` olan dosyayı, bununla birlikte `Installed ...` satırında belirtilen klasördeki bağlantıyı (veya her ikisini de) silin. `wing` dosyası `agora`'ya bir bağlantı değilse, başka bir programdır: onu bırakın. Linux'ta ayrıca `~/.local/bin/agora-desktop-linux-x86_64.AppImage` dosyasını silin. macOS'ta `/Applications` klasörüne ya da `~/Applications` klasörüne yerleştirilmiş `Agora.app`'i silin. Windows'ta `(Get-Command agora.exe).Source` komutunu kullanarak programın konumunu belirleyin, ardından bu klasörde `agora.exe` ve ikinci adı `wing.exe` olan dosyaları silin; `wing.exe` başka bir program ise bırakın. Sadece Agora’ya ait olan kurulum klasörü silin. Diğer ilgili dosyalar, ortak araç klasöründe kalın. Desktop uygulamasını da kurduysanız, onu kapatın ve **Ayarlar → Uygulamalar → Kurulan uygulamalar** sekmesinden ayrı ayrı kaldırın.
3. **Klasörü `PATH`'ten al.** Linux ve macOS'ta `~/.profile` dosyasından ve `~/.bashrc`, `~/.bash_profile` veya `~/.zshrc` dosyalarından `# added by the agora installer` ile biten satırı sil. Fish kullanıyorsan, `~/.config/fish/conf.d/agora.fish` dosyasını sil. Windows'ta, başka bir araç kullanmıyorsa kullanıcı `PATH`'inden klasörü kaldır.
4. **Verilerinizi saklayın veya silin.** [ayarlar dizini](#find-your-settings-in-powershell) (varsayılan olarak `~/.agora`) bu makinenin kimliğini, ayarlarını ve günlüklerini tutar, ve Agora’yınizi çalıştıran makinede oturum açmalar ve tarih. Sadece bu Agora’yı tekrar kullanmayacağınız zaman silin: geri getirilemez.

## Sorun giderme

Etkilenen makinede `agora doctor` komutunu çalıştırın. Disk uyarı, veri klasörünün bulunduğu diskin %10'dan az veya 5 GB'den az boş alan olması durumunda veri klasörünü ve kalan boş alanını belirtir. Diskin tamamen dolu olması, bir başarısızlık olarak raporlanır. Veri klasörüne ait diskteki boş alanın artırılması; çalışan ajanlar devam eder. Başlatma, sadece okunabilir bir disk veya erişim reddedildiğinde, hizmeti çalıştıran hesabın belirtilen klasöre yazma yetkisine sahip olduğunu ve diskin yazılabilir olduğunu kontrol edin. Raporlanan sorunun düzeltilmesi sonrası başlangıç işlemini yeniden deneyin.

| Gördüğünüz durum | Yapılacak işlem |
| --- | --- |
| `agora: command not found` (Windows’ta “not recognized”) | Yeni bir terminal açın. Sorun sürerse yukarıdaki [sisteminize uygun adımları](#1-install-the-program) izleyin. |
| `error: ssh-keygen from OpenSSH 8.1 or newer is needed ...` | OpenSSH’i kurun veya güncelleyin. Windows’ta Ayarlar → Sistem → İsteğe bağlı özellikler → OpenSSH İstemcisi yolunu kullanın. Kurulum betiğini yeniden çalıştırın. |
| `error: run this as the user who will use agora, not as root ...` | Komutu `sudo` olmadan çalıştırın. |
| `error: this Linux uses musl libc (Alpine?) ...` | Bu sistem için hazır sürüm yok. Kaynak koddan derleyin (`cargo build --release -p agora`). |
| Tarayıcı açılmıyor | `agora web` komutu tarayıcıyı açar veya açmanız gereken adresi yazdırır. |
| Oturum açma adresinde kodun kullanılmış veya süresi dolmuş olduğu yazıyor | Yeni bir adres için `agora web` çalıştırın. Her kod tek kullanımlıktır ve 10 dakika geçerlidir. |
| `agora status`, Agora hizmetinin veya yerel hizmetin çalışmadığını söylüyor | `agora doctor` çalıştırın ve gösterdiği günlük dosyasına (`~/.agora/logs/hub.log` veya `node.log`) bakın. |
| Windows’ta kurulumdan bir süre sonra `agora` çalışmayı durduruyor | Windows Defender `agora.exe` dosyasını karantinaya almış olabilir. [Başlarken](../getting-started.md) sayfasındaki “Windows Defender” açıklamasına bakın. |
