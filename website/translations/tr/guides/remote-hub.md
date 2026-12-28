# Hub’a telefondan veya başka bir şehirden erişme

Bu sayfa [rehberlerin](README.md) bir parçasıdır. Önce [Agora’yı kurup açın](install.md).

ADR-0067’nin 3. ve 4. aşamalarını kapsayan bu rehber, Agora’yı ekransız bir sunucuya (VPS) kurup telefonunuzdan veya dizüstü bilgisayarınızdan açmanın üç yolunu anlatır. Tünel yöntemi C bölümündedir. **Mümkünse Tailscale kullanın.** Böylece hub’a yalnızca Tailscale ağınızdaki cihazlar, yani kendi cihazlarınız ve makineyi veya ağı paylaştığınız kişilerin cihazları erişebilir. İnternete açık bir adres de kullanabilirsiniz. Bu durumda internetteki herkes hub’a ulaşabilir. Tek korumanız ekran parolası ve sertifikadır.

**Masaüstü uygulamasını mı kullanıyorsunuz?** [Masaüstü uygulamasını bağlarken](install.md#connect-the-desktop-app) **Bu adresten al** seçeneğini kullanın veya `agora hub ca` çıktısındaki sertifikayı yapıştırın. Bağlanmadan önce uygulamadaki parmak izini Agora’nın çalıştığı makinedeki `agora hub fingerprint` çıktısıyla karşılaştırın.

Dışarıdan erişime izin vermeden önce `agora password set` ile bir ekran parolası belirleyin. Başka bir makineden kodla oturum açarken hem kodu hem de ekran parolasını girin.

## Sahibinden onay isteyerek oturum açma

Bu yöntemi ikinci bir cihazda kendi hesabınızı açmak için kullanın. Yeni tarayıcıda onay veren sahibin hesabı açılır. Başka bir kişiye ayrı hesap vermek için [Ekip olarak çalışma](team.md) rehberini izleyin.

1. Yeni cihazda Agora adresinizi açın. **Sahibinden bu tarayıcıyı onaylamasını iste** seçeneğine basın. Sayfayı açık tutun. Altı haneli bir sayı göreceksiniz.
2. Sahip olarak oturum açtığınız bir pencerede **Bir tarayıcı oturum açmak istiyor** kartını bulun. Altı rakamın tamamını yeni tarayıcıdaki sayıyla karşılaştırın. Pencereler parmak izi de gösteriyorsa onu da karşılaştırın. Herhangi bir fark varsa veya isteği siz başlatmadıysanız **Reddet** seçeneğine basın.
3. İki ekran eşleşiyorsa **Numaralar aynı…** seçeneğine basıp istendiğinde **Evet, aynı** ile onaylayın. Yeni tarayıcı hesabınızı otomatik olarak açar.

Yeni tarayıcı bir cihaz anahtarı sunuyorsa ve kartta parmak izi görünüyorsa güvenilir bir cihazda **Makinelerimde de güven** seçeneği çıkabilir. Başlangıçta işaretli değildir. Yalnızca parmak izleri eşleşiyorsa ve yeni tarayıcının makinelerinizdeki işlemleri onaylamasını istiyorsanız işaretleyin.

İsteğin süresi dolarsa veya istek reddedilirse **Yeniden sor** seçeneğini kullanın. Oturum açtığınız bir pencere yoksa **Bunun yerine kod kullan** seçeneğine basın ve Agora’nın çalıştığı makinede `agora hub login` komutunu çalıştırın.

## Adresi denetleme ve telefonda açma

Sahibi olarak, **Ayarlar** → **Oturum ve kilit**'yi açın. **Her yerden erişim**'ün altında **Oturum açtığınız yerler**'ü bulun.

- **Ekran parolası** birini ayarladığınızı gösterir. **Dinlenen adres** kullanılan adres ve portu gösterir.
- **Tailscale** oturum durumunu gösterir. **Agora’nın kurduğu Tailscale adresi** bölümünde Agora yapılandırılmış ad ve port gösterilir. **Herkese açık adlar** bir proxy için yapılandırılmış isimleri listeler.
- **Başka bir cihazdan açın** seçeneğinde, QR kodunun yanında yer alan adresi kontrol edin. Telefonunuzla bu adresi okuyun ve giriş yapın. Tailscale adresi ise, telefonunuzu aynı tailnet'e bağlamadan önce bağlayın.

QR kodunu da **Ayarlar** → **Cihazlar ve güven** → **Cihaz ekle** bölümünde tarayabilirsiniz. Diğer cihazda **Sahibinden bu tarayıcıyı onaylamasını isteyin** seçeneğini seçin. Onay before onay vermeden, orada gösterilen numarayı mevcut pencerede gösterilen isteği karşılaştırın.

QR kodu mevcut pencerenin adresini içerir, sayfa yolu veya giriş bilgileri olmadan. Eğer pencereyi `localhost` ya da `127.0.0.1` adresinde açtıysanız, QR kodu yoktur. Telefonunuz erişebileceği adres üzerinde pencereyi açın, sonra kart'a dönerken.

**İnternete açık** uyarısı, Tailscale Funnel'in etkin olduğunu belirtir. **Başka bir Tailscale kuralı** demek, ayrı bir şekilde ayarladığınız kuralın aynı portu kullandığını ifade eder.

Eğer kart sadece okunabilirse, sunucuya Tailscale kurmak için A bölümüne bakın. Eğer **Tailscale erişimini aç** seçeneği mevcutsa, güvenilir bir cihazda seçin. Cihaz değişikliği imzalar ve hub çalıştırılan makine bu imzayı kontrol eder. Adresin görünmesini bekleyin. **Tailscale erişimini kapat** seçeneği, burada kurulan erişimi kaldırır. Değişiklik başarısız olursa, tekrar denemeden önce ekran şifresi, Tailscale giriş ve port kullanılabilirliği kontrol edin.

Düğme bu kartta, **Ayarlar** → **Oturum ve kilit** altında (**Cihazlar ve güven** QR kodunun olduğu yer olan **Cihaz ekle**'ün altında değil). Sadece tüm bunlar doğru olduğunda görünür:

- Hub çalıştırılan makine, bu pencereyle iletişim kurulan makinedir, yani hub'ın kendi makinesidir;
- Öncelikle bir **Ekran parolası** ayarladınız (kart, bunu yapmadığınız sürece belirtir);
- Makinenin politikası onu izin verir. Varsayılan olarak bu durumdadır; `remote.from_window = off` satırı butonları kaldırır. Sonra A bölümündeki terminal adımlarını kullanın.

## Gereksinimler

Windows'tan bir Linux sunucusuna bağlanıyorsanız, PowerShell'i açın ve `ssh user@server` komutunu kendi kullanıcı adınız ve sunucu adınızla çalıştırın. Bu SSH oturumunda sunucu komutlarını çalıştırın. Özellikle B bölümünde `sudo loginctl` komutu, Linux sunucusunu yapılandırır. Windows bilgisayarınızdaki bir hub için aynı ağdan erişim için [yerel ağ adımlarını](add-a-machine.md#1-let-your-agoras-machine-listen-on-your-network) kullanın.

- SSH ile erişilebilen bir sunucu (Linux, `systemd` ile; aşağıda verilen komutlar bu sunucu için), ve `PATH`'indeki `agora` binary'si.
- Tailscale yoluna göre: Sunucuda ve telefonunuzda veya bilgisayarda Tailscale kurulup giriş yapıldı (`tailscale up`), tailnet için MagicDNS ve HTTPS sertifikaları etkinleştirildi (Tailscale yöneticisi sayfası, DNS sekmesi).

## A. Sunucu ve Tailscale (önerilen)

Hub, sunucunun kendi loopback adresinde kalır. Tailscale bunu bir gerçek HTTPS adıyla verir, bu nedenle sertifika uyarıları olmaz.

1. **Sunucuda Agora’yı başlatın**, SSH oturumundan:
   ```
   agora --ui none
   ```
   İlk çalıştırma sırasında `1`'i seçin ("Agora burada başlatılmalı"), ardından "Kendi makinelerinizin diğerlerini bağla mı?" sorusuna `n`'i seçerek hub sadece bu makinede dinler. Yeniden başlatıldığında ajanların geri dönelmesi ve giriş sırasında başlatılması konularında seçim yapın. `--ui none` komutu, pencere açılmadan hub ve düğümü başlatır.
2. **Ekran parolasını ayarladı** (iki kez sorar ve yazarken hiçbir şey göstermez; en az 8 karakter olmalıdır):
   ```
   agora password set
   ```
   `Screen password set. A sign-in from another machine now needs it; ...`'i yazdırıyor.
3. **Tailscale yolunu açın:**
   ```
   agora remote tailscale --serve
   ```
   Sertifikaya eklediği isimleri ve açmak için adresi yazdırır. Kendi terminalinizden adresi kullanın.
   ```
   Open Agora from a phone or laptop on your tailnet at https://myserver.tail1234.ts.net:8443/ (sign in with a code and the screen password).
   ```
   `--serve` HTTPS port 8443'ü (`--port N` ile başka bir port) üzerinde `tailscale serve` ile hub'ı yayınlar. Agora bu kuralı ekler ve unutmaz; diğer `tailscale serve` kurallarını hiçbir şekilde değiştirmez ve port zaten kendi kullanıyorsa `remote.serve_port_in_use` ile durdurur. Tailscale kurulmamışsa veya giriş yapılmamışsa, bunu belirtir (`remote.tailscale_missing`, `remote.tailscale_logged_out`) ve hiçbir şey değişmez. HTTPS'yi onaylamak için beklerse, `tailscale serve status` komutu gösterilen linki açıp tekrar çalıştırır.

   Hub, canlı bağlantılar (pencere içindeki WebSocket) nasıl açılabilirlerini sınırlar: bir adresin aynı anda 30 bağlantı açabilmesi, ardından her 2 saniyede bir 1 bağlantı açılması ve tüm hub'un aynı anda 300 bağlantı açabilmesi, ardından her saniyede 10 bağlantı açılması mümkündür; bu sınırı aşıldığında `429 ws.rate_limited` yanıtı verilir ve pencere kendi kendine kısa bir bekleme süresi sonra tekrar denemeye çalışır. `tailscale serve` komutu adres başlığı belirtmez, bu yüzden onun üzerinden gelen herkes bir **adres** olarak sayılır: onun arkasında bulunan birçok pencere bu 30 bağlantı ve her 2 saniyede bir yeniden doldurulma sınırını paylaşır (hub yeniden başlatıldığında tüm pencere aynı anda tekrar bağlanır ve bazıları birkaç saniye bekleyebilir). Aynı durum, bir tünel veya proxy aracılığıyla gelen ziyaretçilerin adresini göndermeyen bir sistemde (Bölüm C, her ziyaretçinin kendi adresini vermesi için kullanılan başlığı adı verir) geçerlidir. Hub'ın kendi makinesi hiçbir şekilde sınırlanmaz.
4. Sunucuda **Giriş kodunu al**: `agora hub login` baskılar `Sign-in code for the web app: ... (valid for 10 minutes).`
5. **Telefonunuzda adresi açın** ve Tailscale ile giriş yapın. **Kod** ve **Ekran parolası** girin, sonra **Oturum aç** seçin. İstiyorsanız sayfayı ev ekranına ekleyin.

Sunucuda `agora remote status` komutunu çalıştırın. Çıktının ilk satırında `127.0.0.1:7443` gibi bir döngü döngüsü adresi gösterildiğinden emin olun. Çıktıda aşağıdaki satırları arayın.
```
This machine: reachable.
Local network: not reachable.
Tailscale: reachable.
…
Tailscale serve: https://myserver.tail1234.ts.net:8443/
Public internet: not reachable.
Screen password: set.
```
Tailscale Funnel açıksa (tüm internete bir şey koyar), `agora remote status` `Public internet: reachable through Tailscale Funnel` ve `agora doctor` uyarır diyor; `tailscale funnel reset` ile kapatın. `agora doctor` aynı şeyleri kontrol eder: Tailscale yanıtları, bir giriş yolu açıkken bir şifre ayarlanır ve hub'ın sertifikası kuyruk adını verir (yeni bir isim birkaç saniye içinde çalışan hub'ın sertifikasına ulaşır).

`--serve` olmadan `agora remote tailscale`, sadece sertifika isimlerini ekler. Başka bir makineye doğrudan bağlanmak istiyorsanız, `tailscale ip -4` komutundan elde edilen tailnet adresini [Bir makine ekle](add-a-machine.md) bölümünde kullanın. Diğer makinede `agora join` çalıştırmadan önce orada belirtildiği gibi yeniden başlatma ve `agora pair open` adımlarını izleyin. Kamu sunucusunda `0.0.0.0` kullanmayın.

**Kapat:** `agora remote off` listedeki isimleri kaldırır (sonraki hub başlatma sırasında sertifika bunları düşürür) ve Agora tarafından eklenen tek servis kuralı kaldırılır. Kendi portunuzda ya da başka bir portta değiştiğiniz veya eklediğiniz bir kural, tam olarak orijinal halinde kalır.

## B. Sunucu ve internete açık bir adres

Bu, Tailscale olmaması durumunda sadece kullanılır. İnternet üzerindeki herkes hub'ın portuna erişebilir ve bir kod ve bir parola deneyebilir; onları engelleyen şey ekran şifresi (yavaş hash, artan engelleme, denetlenen) ve giriş kodudur. Sertifika, hub'ın kendi sertifikası olduğu için tarayıcı uyarı verir: tarayıcı uyarı bölümünde sertifika açın (sertifika görüntüleyicisi hub'ın sertifikasını listeler ve üstünde hub'ın sertifika yetkilisini gösterir), yetkili sertifikanın SHA-256 parmak izini `agora hub fingerprint` ile karşılaştırın ve bu adres için onay verin. Hub'ın sertifika yetkilisini (`ca.pem`) cihazın güvenilir sertifikalarına eklemeyin; aksi halde cihaz her siteyi bu yetkili olarak algılayacaktır (T85 tehdit modelinde). Tailscale mümkün olduğunda, bölüm A, tarayıcılara inanılabilir bir sertifika sağlar. Aynı zamanda sonraki açılış hız kazanır: Chrome ve Edge, uyarı onaylandığında hub'ın her açılışında tam ekranı (yaklaşık 1 MB) yükler; masaüstü uygulaması ise her durumda bu bilgileri korur.

1. **İlk çalıştırma, açık adres ve portu belirleme.** Sunucunuzdaki bir ağ arayüzünde atanmış olan açık IP adresini kullanın:
   ```
   agora --ui none --listen SERVER-IP:7444
   ```
   IPv6 için, IP'yi parantez içine koyun. Diğer makinelerin bağlanmasına izin vermek için `1`, ardından `y`'ye cevap verin. İstenirse yeniden başlatmadan sonra ajanları geri getirip getirmemeyi seçin. Agora genel adresi kaydeder ve bir ekran parolası belirleyene kadar hub'ı başlatmayı reddeder:
   ```
   Error remote.password_required: No way in from outside is turned on without a screen password. Set one first with `agora password set`, ...
   ```
   Bir genişletme dinleme adresi (`0.0.0.0` veya `::`) ağ arayüzlerinde genel olarak dinler. Agora, başlatıldığında bu adresleri kontrol eder. Sadece LAN üzerinde çalışan bir sunucuda genişletme, bu hatayı olmadan başlatabilir.
2. **Şifre ayarla**, sonra gerçek başlata:
   ```
   agora password set
   agora --ui none
   ```
3. **Çıkışlar ve yeniden başlatmalar boyunca devam edin:**
   ```
   agora service install
   sudo loginctl enable-linger "$USER"
   ```
   `agora service install`, hub ve düğüm için bir kullanıcı hizmeti kaydeder (yönetici hakkı yoktur). Linux'de bir kullanıcı hizmeti yalnızca oturum açmadığınız sürece çalışır; Agora asla kendi kendine açmaz ve çalıştırılacak satırı yazdırır. Bu oturumda kullanıcı servis yöneticisi olmadığını söylüyorsa, normal bir SSH oturumuyla (`su` değil) tekrar giriş yapın veya `systemctl --user`'ü çalıştığını kontrol etmek için bir kez çalıştırın.
4. **`https://SERVER-ADDRESS:7444/` adresine açılır**, parmak izi kontrol edilerek sertifika uyarı mesajı kabul edilir ve `agora hub login` kodu ile ekran şifresi kullanılarak giriş yapılır.

Hub, başlatıldığında ağ adreslerini kontrol eder. Ağ değişikliği sonrası `agora doctor` komutunu çalıştırın ve genel adres uyarınsızlığı arayın. Dış erişim etkin iken, `agora password clear` parolayı silmeye reddeder.

**Genel adres üzerinde dinleme durdurun.** Bir kesinti planlayın ve SSH oturumunuzu açık tutun. `agora remote off` yönetilen Tailscale ve proxy ayarlarını kaldırır ancak dinleme adresi değişmez. Lokal erişim için sunucuya bu komutları çalıştırın.

```
agora down
agora --ui none --listen 127.0.0.1:7443
agora remote status
```

Dinleme adresinin `127.0.0.1:7443` olup olmadığını kontrol edin. Şifreyi silmeden önce Tailscale veya proxy erişimlerini kontrol edin.

## C. Sunucu ve tünel ya da ters vekil sunucu (Cloudflare Tunnel veya kendi sunucunuz)

ADR-0067 rung 4. Telefon veya bilgisayarınızın tailnet üzerinde olamayacağı ve hub'ın internete açılmaması istenen durumlarda kullanılır: sunucada (Cloudflare Tunnel için `cloudflared`) bir bağlayıcı dışa dönerek sağlayıcıya bağlanır ve sağlayıcı, kendi host adınızı gerçek sertifika ile sunar. **Hub, bu ad altında tamamen internetten erişilebilir hale gelir.** Açmadan önce aşağıdaki paragrafı okuyun.

**İlk olarak, ana bilgisayar adına tek giriş (single sign-on) ile erişim katmanı ekleyin. Bu, şiddetle önerilir.** Cloudflare'de bu, Cloudflare Access'tir: Zero Trust panelinde, ana bilgisayar adı için bir "kendi sunucu" uygulaması ve sadece kendi hesabınızı izin veren bir politika ekleyin. Bu durumda sadece isminizle belirlenen kişiler, Agora giriş sayfasına ulaşır ve ekran şifresi ve giriş kodu, tek bir engel yerine ikinci bir engel olur. Bu yapı olmadan, internet üzerindeki herkes hub'a kod ve şifre girişlerini denebilir; sadece 1. katın kilitlenmeleri ile engellenir. Agora bu işlemi kontrol edemez; sadece her zaman bunu belirtir (`agora remote status`, `agora doctor`).

`agora remote proxy`'yi açtığınızda hub'un ne yaptığı ve sadece bu durumda:

- Gerçek adresi için bir ziyaretçinin gerçek adresi için **bir** başlık tarafından güvenilir, bu başlığı belirttiğiniz ve sadece bu makineden (bağlantı kurucu) ya da listede belirttiğiniz bir proxy adresinden gelen bağlantılar için geçerlidir. Başkalarının bu başlığı kopyası göz ardı edilir. Proxy, her istekte bu başlığı kendisi ayarlamalı ve ziyaretçiden geleni geçersiz kılmalıdır; asla `X-Forwarded-For` adını kullanmamalıdır, çünkü proxy bu başlığı ekler.
- Bir proxy ziyaretçisi "makinede sahip" değildir: ekran şifresi ve giriş kodu, onun üzerinden gelen herkes için geçerlidir ve her ziyaretçi adresi kendi bloklandığı ve kendi canlı bağlantı açma sınırına sahiptir (aşağıda A'ya bakılacak şekilde, bu durumda hepsi tek bir sınır paylaşır).
- Sadece verdiğiniz ana bilgisayar adlarını cevaplar (ve makinenin kendi döngü adlarını da). Başka bir `Host`, ya da başka bir sitenin tarayıcı `Origin`'i reddedilir (`421` / `403`), canlı bağlantı (WebSocket) da dahil olmak üzere.

Adımlar, sunucuda (hub zaten döngüsel olarak bir ekran şifresi ile çalışmalıdır; yukarıdaki A bölümünde bakın):

1. **Ekran parolasını ayarladı** eğer ayarlanmamışsa: `agora password set`.
2. **Tüneli sağlayıcının kendi araçlarıyla oluştur** (Agora, Cloudflare kimlik bilgilerini içermez ve `cloudflared`'ü çalıştırmaz). `cloudflared` için, bu satırlar boyunca yapılan bir yapılandırma, hub'daki ana bilgisayar adını geriye dönük olarak işaret eder. Hub, `cloudflared`'nin kontrol edemediği kendi sertifikasıyla HTTPS konuşur, bu nedenle şunları yapmamanız söylenir:
   ```
   tunnel: YOUR-TUNNEL-ID
   credentials-file: /home/you/.cloudflared/YOUR-TUNNEL-ID.json
   ingress:
     - hostname: agora.example.com
       service: https://127.0.0.1:7443
       originRequest:
         noTLSVerify: true
     - service: http_status:404
   ```
   `agora remote status` dosyasının ilk satırındaki portu kullanın. Pencere, `ingress` satırlarını doldurmuş şekilde gösterir; kopyalayabileceğiniz şekilde: Ayarlar, Giriş ve kilitleme, "Cloudflared için satırlar". Aynı ana bilgisayar adı için Cloudflare Access uygulamasını şimdi başlatın (üstte).
3. **Hub'a onay vermesini söyle:**
   ```
   agora remote proxy --trust-header CF-Connecting-IP --host agora.example.com
   ```
   Başlık adı `CF-Connecting-IP`, Cloudflare tarafından ziyaretçinin adresi için belirtildiği şekilde kullanılır. Cloudflare'ı kullanmıyorsanız, sağlayıcınızın ya da proxy'nizin kendi adresini kullanın ve proxy başka bir makineden bu makineden bağlanıyorsa `--proxy-addr IP` (en fazla 4) kullanın. Adı ve başlık yazılır ve Erişim önerisi tekrar edilir. Çalışan hub birkaç saniye içinde bu bilgileri alır; yeniden başlatma gerekmez.
4. **`https://agora.example.com/`'yi açın**, erişim katmanını geçin, ardından `agora hub login` kodu ve ekran şifresi ile giriş yapın.

`agora remote status`, `Trusted proxy: on, answers agora.example.com, real address from the "cf-connecting-ip" header` ve internet uyarısını gösterir; `agora doctor` her seferinde uyarır, şifrenin eksik olması durumunda başarısız olur ve hub'ın bu makinenin ötesine de dinlemesi durumunda uyarır (`127.0.0.1`'de başlat, böylece proxy tek giriş yolu olur). **Kapat şunu:** `agora remote off`, güveni kaldırır (konnektör siz durdurana kadar çalışmaya devam eder; Durdurun ve Access uygulamasını da silin).

**Dıştan kontrol edin ve tek boşluğu bilin.** Hub, makinede sahibin kendi tarayıcısını, `127.0.0.1`'e yönlendiren bir proxy ile aynı `Host` değerini gönderen, adres başlığı göndermeyen ve başka bir proxy başlığı ekleyen (Nginx'in `proxy_pass` komutu bunu tam olarak yapar, `Host` ve `proxy_set_header` ayarları yapılmazsa) bir isteği sahibin tarayıcısından ayırt edemez; bu tür bir istek sahibin olduğu kabul edilir ve ekran şifresi istenmez. (Sadece genel isim sayfasından gelen POST veya WebSocket istekleri yakalanır çünkü `Origin` genel sunucu adını belirtir; basit bir sayfa yükleme `Origin` içermez, bu yüzden boşluk burada kalır.) Bir tünel bağlayıcısı genel sunucu adını gönderir, bu ad, sahibin yetkilerini reddeder; ancak başka bir proxy ayarlanırsa genel `Host` ve adres başlığı eklenir ve bu durum aktif hâle geldiğinde, mobil veri ile telefon üzerinden sunucu adı açılır ve giriş isteği şifre istenir.

**Tailscale ile aynı anda hizmet verir.** `tailscale serve` ziyaretçileri de geri dönüşten geliyor, makinenin `.ts.net` adı `Host` olarak. Proxy açıkken, bu ad hub'ın zaten yanıtladığı isimlerden biridir (`agora remote tailscale --serve`'in sertifikasına koyduğu adlar ve host of `<hub dir>/public-url`, `--host` isimleriniz olarak sayılır, her üçü için de bir liste, birkaç saniyede bir tekrar okunur), bu nedenle kendi `--host`'üne ihtiyaç duymaz; Herhangi bir isim `421` alır. `tailscale serve` tek başına (proxy yok), bu makineden bir proxy'nin başlıklarını taşıyan bir istek (`tailscale-*`, `x-forwarded-*`, `via`, ...) aynı şekilde değerlendirilir: bir `Host` veya bu isimlerden biri olmayan `Origin`, `421` / `403`'ü alırken, bu başlıkların hiçbirinde (bu makinedeki pencere, `agora` komutları, kıvırcık) bir istek dokunmaz. `agora remote tailscale --serve` olmadan elle yaptığınız bir `tailscale serve` kuralı, hub'ın bilmesi için bir isim bırakmaz, bu nedenle orada hiçbir şey yargılanmaz: bu ziyaretçiler önceki gibi yalnızca ekran şifresiyle kontrol edilir. Ve `tailscale serve` hiçbir adres başlığı ayarlamadığından, hepsi daha önce olduğu gibi bir bilinmeyen adres giriş kovasını ve canlı bağlantıların açılmasında bir bilinmeyen adres sınırını paylaşırlar (bir kerede 30, sonra her 2 saniyede bir).

**Hasarlı bir ayar dosyası.** `<hub dir>/remote-proxy` zarar görürse, çalışan bir hub, dosya iyi olana veya kaldırılana kadar Host ve Origin kontrolleri de dahil olmak üzere son iyi ayarları tutar; zarar görmüş bir hub hiçbir proxy'ye güvenmez ve hiçbir Host veya Origin'i kontrol etmez. `agora remote status` ve `agora doctor` böyle diyor; `agora remote off` ve `agora remote proxy` ile tekrar düzeltin.

**Bu ne yapmaz.** Diğer makinenizin düğümleri kendi sertifikalarıyla hub'a doğrudan bağlanır; bu tünel üzerinden gitmez ve bu rehber bu bağlantıyı kurmaz. `agora remote proxy` bağlayıcıyı başlatmaz veya durdurmaz. (Proxy açıkken, her giriş yapılan pencere "İnternette … deneme ile erişilebilir" diye gösterilir, çünkü terminal komutları bu şekilde çalışır.)

**Bir pencerenin bir şekilde açıldığı şey, başarısız olmak yerine ne diyor?** (ADR-0067 Değişiklik A, A6). Bir tailnet (`.ts.net`) adında veya genel bir isimde açılan bir pencere, hub listeleri hub'ın kendi bağlantı noktalarına ulaşamaz ve adını bir birleştirme makinesine vermemelidir. Bu yüzden "Bir makine ekle" adımları, `wss://HUB:7443`'i hub'ın dinlediği adresle (bir `agora hub code` baskısı) doldurmak ve nedenini söylemek için gösterir ve bir önizleme, önizlemelerin yalnızca hub'ın kendi adresi ve portunda açık olduğunu söyler, bunun yerine "Önizlemeler bu pencereden mevcut değildir".

**Gerçek bir tünel ile test edilmeyen şey nedir?** Yukarıdaki tüm şeyler, bir sanal proxy ile test edildi: bu makinede gerçek `agora` hub süreci ve gerçek soketler, proxy tarafından gönderilen başlıkların el ile yazılmasıyla. Hâlâ hiçbirisi gerçek Cloudflare Tunnel veya başka bir gerçek proxy arkasında çalıştırılmadı. Özellikle bu, sağlayıcı belgelerinden alınmış ve doğrulanmamıştır: her istekte `CF-Connecting-IP` ayarlanıyor ve kullanıcı tarafından oluşturulan kopyası üzerine yazılır, hub'a ulaşan `Host` publik isimdir (bağlantıcının varsayılanı), hub'ın sertifikasına `noTLSVerify` kabul edilir, WebSocket yükseltmeleri ve `Origin` bir tarayıcı tarafından gönderildiği gibi geçer. Eğer `Host` veya `Origin` başka bir şey olarak gelirse, hub `421`/`403` cevabı verir ve hiçbir şey çalışmaz, bu güvenli bir hata durumudur; herhangi bir şeyi gevşetmeden önce geleni yakalayın. Gerçek mobil ağ üzerindeki bir telefon da denendi.

Burada kapsanmamış: pencereden kod ajanlarını kurmak (ADR-0087).

## Sorun giderme

| Gördüğünüz durum | Yapılacak işlem |
| --- | --- |
| `remote.password_required` | `agora password set` çalıştırın ve komutu tekrarlayın. |
| `remote.tailscale_missing` / `remote.tailscale_logged_out` | Tailscale’i kurun veya oturum açmak için `tailscale up` çalıştırın. |
| `remote.tailscale_unreadable (bad_name)` | Tailscale’in bildirdiği makine adı geçerli bir `.ts.net` adı olmadığı için Agora bu adı kullanmaz. Makineyi Tailscale’de yeniden adlandırın. |
| `remote.tailscale_not_operator` | Linux’ta `tailscale serve` komutunu yalnızca root veya Tailscale operatörü kullanabilir. Bir kez `sudo tailscale set --operator=$USER` çalıştırın ve komutu tekrarlayın. |
| `remote.serve_port_in_use` | Başka bir bağlantı noktası seçin. Örnek: `agora remote tailscale --serve --port 9443`. |
| `remote.password_in_use` | `agora remote status` çıktısını kontrol edin. Yönetilen erişimi `agora remote off` ile kaldırın. Dinleme adresi internete açıksa B bölümündeki adımlarla yerel olarak yeniden başlatın. Ancak bundan sonra `agora password clear` komutunu tekrar deneyin. |
| `remote.proxy_header_invalid` / `remote.proxy_host_invalid` / `remote.proxy_addr_invalid` | Sade bir başlık adı, adres, joker karakter veya bağlantı noktası içermeyen genel sunucu adları ve IP adresleri kullanın. |
| Tarayıcıda `421` / `403` (`proxy.host_not_allowed`, `proxy.origin_not_allowed`) | Adres çubuğundaki ad `--host` ile verdiğiniz adlar, hub’ın sertifika adları ve `public-url` sunucusuyla eşleşmiyor olabilir. Vekil sunucu da `Host` veya `Origin` başlığını değiştirmiş olabilir. Doğru adla `agora remote proxy` komutunu tekrar çalıştırın. |
| `agora remote status` vekil sunucu dosyasının bozuk olduğunu bildiriyor | `agora remote off` ve ardından yeniden `agora remote proxy` çalıştırın. |
| Parolayı unuttunuz | Sunucudaki etkileşimli terminalde `agora password set` çalıştırın. Yeni parolanız ve `agora hub login` ile alacağınız yeni kodla oturum açın. |
