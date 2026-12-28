# Makine ekleme

İkinci bir bilgisayarı (dizüstü bilgisayar, masaüstü bilgisayar veya ağınızdaki bir sunucu) mevcut Agora’nıza bağlayarak o bilgisayardaki ajanları da aynı pencerede görebilirsiniz. Agora her iki makinede de kurulu olmalıdır. Yeni makinede [Agora’yı kurma ve açma](install.md) rehberinin yalnızca ilk adımını uygulayın. İki makinenin aynı ev veya ofis ağında ya da aynı Tailscale ağında olması gerekir.

**Masaüstü uygulamasını mı kullanıyorsunuz?** [Masaüstü uygulamasını bağlarken](install.md#connect-the-desktop-app) **Bu adresten al** seçeneğini kullanın veya `agora hub ca` çıktısındaki sertifikayı yapıştırın. Bağlanmadan önce uygulamadaki parmak izini Agora’nın çalıştığı makinedeki `agora hub fingerprint` çıktısıyla karşılaştırın.

Bu rehberde **Agora’nın çalıştığı makine**, ilk kurduğunuz bilgisayarı (1. seçenek), **yeni makine** ise eklediğiniz bilgisayarı ifade eder.

## 1. Agora’nın ağınızdaki bağlantıları dinlemesine izin verin

Kurulum sırasında `y`'e "Diğer makinelerinizin bağlanmasına izin verin" yanıtını verdiyseniz, bu adımı atlayın.

Aksi halde Agora sadece kendi bilgisayarında dinler. `agora pair open` (sonraki adım) bunu söyler ve bu bilgisayarin adreslerini listeler:
```
This Agora listens on this computer only (127.0.0.1:7443), so another machine cannot reach it. ... This computer has several
addresses: 192.168.2.111:7443, 192.168.0.131:7443, 100.67.78.90:7443. Run `agora --listen ADDRESS:7443` with the one on that
network, then `agora down` and `agora` ...
```
Agora'nızın makinesinde, yeni makineye ait ağ adresini (burada `192.168.2.111`) seçip çalıştırın:
```
agora --listen 192.168.2.111:7443
```
Yeni adres, bir sonraki başlatma sırasında etkili olur. `agora down` komutunu şimdi çalıştırın, ardından `agora` komutunu girin. Linux'ta giriş hizmeti ile birlikte, `systemctl --user restart agora-hub agora-node` komutunu kullanın. Ekranda terminal arayüzü açılıyorsa, `q` tuşuna basarak komut satırına dönmelisiniz, ardından `agora down` çalıştırılmalıdır. Bu makinede yerel hizmet devam edebilir: Agora’nın sonraki başlatmasında yeni adresi takip eder. **Windows:** Windows Güvenlik Duvarı penceresinde Agora’ya izin verin (özel ağlar). `agora doctor` komutu, diğer makinelerin firewall'da izin verip vermediğini belirtir.

`localhost` adresinde açtığınız bir tarayıcı sayfası yeniden başlatıldıktan sonra Agora’ya erişemez: bu makinede `agora web` komutunu çalıştırarak yeni birimde giriş adresi elde edin (burada `https://192.168.2.111:7443/`). `fe80:` ile başlayan bir link yerel IPv6 adresi tarayıcıda açılamaz: ağınızın yönlendirdiği bir adres üzerinde dinleme yapın.

## 2. Agora’yı yeni makinelerin katılımına açın

**Pencerede** tek bir ajanın görünümündeyseniz **Ana sayfaya dön** seçeneğini kullanın. Solda **Makineler** bölümüne geçin, sayfanın üstünden **Makine ekle** ve ardından **Yeni bir makinenin katılmasına izin ver** seçeneğini seçin. **Yeni makinelere açık** ifadesini ve kalan süreyi görürsünüz. Arama kutusuna **Yeni bir makinenin katılmasına izin ver** yazarak bu seçeneğe doğrudan ulaşabilirsiniz. Aramayı Mac’te ⌘K, diğer sistemlerde Ctrl+K ile açabilirsiniz.

**Ya da Agora makinenizde bir terminalde:**
```
agora pair open
```
`Your Agora is open for new machines for 10 minutes.`, parmak izi (`This Agora's fingerprint is 1A6E 5085 6990 583D 1088 4D8A.`) ve `Waiting for a machine.` ekrana bırak diyor.

## 3. Yeni makineden katılın

Yeni makinede, bir terminale:
```
agora join
```
Ağınızda üç saniye boyunca açık bir Agora arar ve sorar:
```
Found your Agora "desk" at 192.168.2.111:7443. Its fingerprint is 1A6E 5085 6990 583D 1088 4D8A. Compare it with what `agora pair open` shows on your Agora: if it is not exactly the same, answer no. Is it the same?  [y/N]
```
Eğer bir pencerede katılım başlatırsanız, Agora makinenizde bir terminalde `agora pair status` komutunu çalıştırarak parmak izini görebilirsiniz. İki parmak izinin tam olarak eşleştiğinde yeni makinede sadece `y` cevabını verin. Eğer "çok erken cevap verdim" mesajı gelirse, cevap vermeden önce parmak izlerini tekrar karşılaştırın. Eğer hiçbir şey bulamazsa (bazı ağlar arama taşımayabilir), `agora join 192.168.2.111:7443` ile adresi verin. Sonraki adımda sayıları karşılaştıracaksınız.

Yeni makine sonra bir sayı gösterir ve bekler:
```
Number 417-252. Approve this machine on your Agora: your Agora shows the same number. Waiting for the owner...
```

Sayı görünce, **5 dakika** içinde karşılaştırıp onaylamalısınız. Adım 2'de 10 dakika, istek başlatmak için kullanılır. Sayı sona ererse, yeni bir istek başlatın ve yeni sayıları karşılaştırın.

## 4. Numaraları karşılaştırıp onaylayın

Agora'nızın makinesinde aynı sayı görünür:

- **Pencerede**, istek bildirimi üzerinde **İnceleme**'i seçin veya **Ana sayfa** ya da **Makineler**'yi açın. Tam kart, yeni makinenin adı, sistemi, adresi ve **Numara**'yı gösterir. İki ekran üzerindeki numaralar aynıysa, **Numaralar aynı…**'ı seçin, ardından **Evet, aynı**. Eşleşmiyorsa, **Reddet**'i seçin.
- **Terminalde:** `New machine "laptop" (linux, 192.168.2.50) wants to join. Number 417-252.` ve `Is it the same number on that machine? Approve it? [y/N]`. `y` tipi ve sadece sayılar aynıysa girin. Sorunun göründüğü anda yazılan bir cevap alınmaz (`That key came too soon after the question to be an answer.`): her iki sayıya da bakın, sonra cevap verin. `Approved. "laptop" is joining.` diyor

Yeni makine şöyle der:
```
Joined. This machine is "laptop". The certificate authority fingerprint for your Agora (SHA-256) is 1A:6E:50:...; the owner can check it with `agora hub fingerprint`.
```
Eğer Agora yeni makinede zaten çalışıyorsa, ardından şöyle der:
```
Start this machine with `agora`; it connects to your Agora by itself. The first time, it asks whether to start when you log in, so this machine is back after a restart.
```
Eğer daha fazla şey söylemiyorsa, `agora` ile başlatın. Agora zaten çalışıyorsa ve yeni bağlantı için yeniden başlatılması gerekirse, yerine `agora down` komutunu çalıştırın, sonra o makinede `agora` komutunu çalıştırın. Aşağıdaki tarayıcı güvenliği onayı için sadece cevap verin, ardından makinenin Agora penceresinde çevrimiçi hale gelmesini bekmeden önce yeniden başlatın. Yeniden başlatma, bazı makinelere ait ajanları sonlandırabilir; ajanların çalışmasını sürdürmesi için [kısıtlamalar](keep-confined-agents-running.md) ile ilgili kontrol edin. Yeni makine tarayıcı güvenliği sunuyorsa, bu makinenin imza değerini **Ayarlar** > **Cihazlar ve güven** bölümündeki ile karşılaştırın. Sadece eşleşirse `y` cevabı verin. Hâlâ tarayıcı giriş yapılmamışsa, önce giriş yapın, sonra yeni makinede `agora node trust --from-hub` komutunu çalıştırın ve [Bir ajan başlatma](add-an-agent.md), adımı 2'de belirtilen şekilde imza değerlerini karşılaştırın.

Agora’yıniz, biri katıldıktan sonra (`Your Agora is closed to new machines again.`); bir sonraki için tekrar açtıktan sonra yeni makinelere kapanır.

## 5. Yeni makineyi başlatın veya yeniden başlatın

Yeni makinede `agora join` tarafından yazılan talimatları izleyin. Başlamadan önce bir yeniden başlatma istenirse, önce `agora down` komutunu çalıştırın. Sonra Agora’yı tek seferde başlatın:
```
agora
```
Yeni bir kurulumda, `Bring agents back by themselves after a restart? [Y/n]`'e sorabilir (Enter evet). Yerel hizmeti başlatıyor. Masaüstü olan bir bilgisayarda, Agora pencerenizi yeni makineden açar. Bir SSH oturumunda veya ekran olmadan Linux'de yerel hizmeti başlatır ve terminalin kapatılmasının bunu durdurup durduramayacağını söyler. Tarayıcı adresine ihtiyacınız varsa `agora web`'i orada çalıştırın. Bir arayüz açmadan başlatmak için herhangi bir terminalden `agora --ui none` kullanın.

O tarayıcı penceresine giriş yapmak için, **Agora'nızın makinesinde** `agora hub login` komutunu çalıştırın ve tarayıcıda kodu girin. Pencereyi açan terminali devam ettirin. Ctrl+C, tarayıcı bağlantısını sonlandırır. Windows, bu terminalin hizmete bağlı olduğunu bildirdiysa, terminali açık tutun.

Giriş hizmetleri olan sistemlerde, `Start Agora when you log in? [Y/n]`'e sorabilir. Girin (evet) bu makineyi bilgisayarın yeniden başlatılmasından sonra geri getirir. `n`'den sonra bilgisayarı yeniden başlatana kadar çalışır. Sonra `agora`'i çalıştırıp tekrar çevrimiçi hale getirin. Sadece bir kez soruyor. `agora service install` daha sonra kurar ve `agora service remove` geri alır. Zaten bir giriş hizmetinin ne zaman olduğunu sormaz. Kimsenin cevap veremeyeceği bir senaryoyla yönetin, hiçbir şey ayarlamaz ve nasıl yapılacağını söyler. `agora status` ve `agora doctor`, Agora'ün kendi giriş hizmetinin kurulmadığını söyler.

Pencerede, sol taraftaki çubukta **Makineler**'yi seçin: yeni makine listede yer alır ve kendi sayfasında **Çevrimiçi** yazmaktadır. Sayfa her makine için rolünü belirtir: Agora çalıştığı makinede **Hub**, diğerlerinde **Makine**, Agora’nın bir kopyasını tutan makinede **Yedek**. Sayfanın üzerinde **Burada bir ajan başlat** seçeneğini seçin ya da **Makine** penceresinde **Ajan başlat** olarak seçin.

**macOS:** İlk kez, macOS, `agora`'nın yerel ağda cihazlar bulabileceğini sorgular. Onaylayınız (Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ), aksi halde makine, Agora’ya ulaşamaz: `agora status` komutu yerel hizmetin bağlanmadığını ve nedenini belirtir. `agora join`, `agora node enroll`, `agora tui --hub`, `agora panel` ve masaüstü uygulama, macOS bu izinleri durdurduğunda da bu onayı isteyen bir liste içinde yer alır. Masaüstü uygulama bu listede kendi satırını da içerir.

Eğer yeni makinede bulunan ajanlar bir akıştan görev alacaksa, **Makineler**'ı açın, makineyi seçin, ardından **İzinler** ve **Akış izni**'ni açın. [Bir makineyi akışa katmak](flow-permission.md) bölümüne bakarak, makineye hangi izin gerektiğini seçip yerel olarak ayarlayın.

## Listeden makine kaldırma

Eğer makine hâlâ çalışıyor ise, önce orada işinizi kaydedin. [Agora’yı kaldır](install.md#remove-agora), adımların 1. adımında belirtilen şekilde yerel hizmetlerinizi ve ajanlarınızı durdurun. Pencereden bir makineyi unutmak, onun ajanlarını durduramaz.

**Makineler** bölümünde çevrimdışı makineyi seçin, ardından **Güncellemeler** → **Unut…**. Soruda makine kimliği kontrol edilmelidir, özellikle iki makinenin aynı ismi olabileceği durumunda. Yeni bir katılmak kodu gerektirmek istiyorsanız, **Yeniden bağlanırsa reddet** seçeneğini seçin. Aksi halde makine tekrar bağlanırsa geri döner. **Unut** ve makine adını onaylayarak doğrulayın. Tarih ve kullanım bilgileri korunur.

Hub makineden bir terminalde `agora hub machines` komutunu çalıştırarak çevrimdışı makinenin ID'sini kontrol edin. O ID ile `agora hub machines forget NAME` komutunu çalıştırın ve onay öncesi adı kontrol edin. Yeni bir katılmayı gerektirmek için `agora hub machines forget NAME --refuse-return` komutunu kullanın. Bu makinede `agora status` komutu, eski sertifikayla yeniden bağlanmaya çalıştığında `auth.device_revoked` hatası rapor eder.

## Bağlantıyı terminalden denetleme

Hub makinede, makineleri ekledikten sonra `agora pair close` komutunu çalıştırın. `agora pair status` ile durumu kontrol edin. Sonra `agora hub machines` komutunu çalıştırarak yeni makinenin ID'sini ve son temasını bulun. Bu ID'yi `agora hub folders --machine ID` komutunda kullanarak hub'un orada bilgisi olan klasörleri görsün. Hub'a erişim için kullanılan cihazları görmek için `agora hub devices` komutunu çalıştırın.

Birlikte katılan makinede, `agora panel`, yerel hizmet aracılığıyla hub penceresini açar. Bu terminali kullanırken açık tutun ve işin bittiğinde Ctrl+C'yi basın.

### Zaten SSH kullanıyorsanız

Hub makinesinde, `agora hub ssh add NAME DESTINATION` komutunu kullanın ve makine adını ile SSH kullanacağınız hedefi girin. Yazdığına göre kurulum komutlarını izleyin. `agora hub ssh` bu makinelere listeler ve birinin bağlanamadığını nedeniyle açıklar: portu hâlâ burada tutuluyor, giriş reddedildi, SSH anahtarı bilinmiyor ya da ulaşılması mümkün değil. Bir kesme çizgisinden sonra tünel, otomatik olarak yarım saat içinde portunu serbest bırakır. SSH hesabı komut çalıştıramazsa, makine Windows'ta çalışıyorsa ya da SSH ayarlarınız bu makineye tek bir bağlantı paylaşıyorsa (`ControlPath`), bunu yapamaz: yerine `sshd_config`'ına `ClientAliveInterval 15` ve `ClientAliveCountMax 3` ekleyin. `agora node stdio` komutunu, yerel kontrol protokolünü standart giriş ve çıkış üzerinden konuşan programlara koruyun. Çağrıyı yerel kontrol sağladığı için bu komutu özel tutun.

## Bir ajanın kurulu sürümünü denetleme

Sahip olarak, **Makineler**'ı açın, bir **Çevrimiçi** makine seçin, **Güncellemeler**'i açın ve **Ajan güncellemeleri**'ni bulun. Adı ile ajanı bulun. **Yüklü sürüm**, o makinede bulunan sürümü ifade eder. **Kurulu sürüm bilinmiyor** demek, makinenin sürümünü bildiğine dair bir bildirim gönderememesidir. Ajan hâlâ yüklü olabilir.

- **Son kontrol edilen**, güncelleyicinin daha yeni bir sürüm aradığı zamanı söyler. **Son güncelleme**, bir güncellemeyi en son ne zaman çalıştırdığını söyler. Her iki sürüm de mevcut olduğunda, daha yeni yapılar değişikliği zamanın yanında `previous → current` olarak gösterir.
- **Kayıtlı kontrol yok** ve **Kayıtlı güncelleme yok** ifadeleri, o eylem için tarih kaydı olmadığını gösterir. **Bu ajan için sürüm kontrolü yok** demek makine, bu ajanın güncellemelerini kontrol edememektedir. Listede, kurulum ya da güncelleme bilgisi olmayan ajanlar atlanır ve gösterilmez.
- Eğer ajan bunu destekliyorsa, **Güncelleme var mı bak** seçeneğini seçip ardından **Bak**'i tıkla. **Güncel** ya da **Sürüm … mevcut** görünmeli. Kontrol, yüklü programı değiştirmez.
- **Güncelle** seçin ve ajanın kendi güncelleme aracıyı çalıştırın. Çalışan bir ajan, yeniden başlatılana kadar mevcut programını kullanır. Bazı ajanda, bir güncelleme butonu sunmazken sürümünü bildirir. Codex, bir terminalde başlangıç güncelleme istemini atlar, bu yüzden buradan güncellemeleri kontrol edin.

## Bir makinede hazır yedek tutma

Başka bir makine, Agora’yı çalışan makinenin kaybı durumunda devam edebilir. Kopya vermek için önce Agora’yı çalışan makinede `agora tui` ile sahibi olarak giriş yapın. Sonra terminalde aşağıdaki komutu çalıştırın.
```
agora hub standby allow laptop
```
Gördüğünüz gibi `laptop may now keep a standby copy of your Agora (permission number 1).` `agora hub standby list`, izin verdiğiniz her makineyi gösterir. `agora hub standby withdraw laptop` izni geri çeker ve makine kopyasını siler. İzni imzalayan cihazı veya onu alan makineyi kaldırırsanız, izin sona erer ve liste bunu gösterir. Makineye hala sahip olduğunuz bir cihazdan tekrar izin verebilirsiniz.

Bu komutu, onayladığınız makinede çalıştırın, ardından Agora’ya katıldığınızda.
```
agora hub standby enable
```
Makine, kopyasını kendisindeki Agora klasörüne (`standby/`) tutar ve Agora çalışırken bu kopyayı günceller. Standby, Agora’ya başlangıçta başlar ve giriş yapıldığında bu ayarlanırsa girişte de başlar. Standby kopyası ağ dinleyici içermez. `agora status` komutunu kullanarak kopyanın Agora’ya uygun olup olmadığını ve son güncelleme zamanını kontrol edebilirsiniz.

**Orijinal makineyi kaybetmeden önce kontrol edin.** "Sonraki" yazan bir kopya hâlâ geçerli adresi olmadan devam etme hakkı kaybı olabilir.

1. Orijinal makinede `agora hub record` komutunu çalıştırın. "Henüz kaydedilmemiş adres yok" mesajı gelirse, sahibi olarak `agora web`'i açın. **Agora'nızın adresini onaylayın** sekmesinde ad ve adresleri kontrol edin ve bu makinede `agora hub fingerprint` ile parmak izini karşılaştırın. Sadece eşleşirse onay verin. Yine `agora hub record` komutunu çalıştırın ve doğru ağ adresine sahip olan **Kaydedilmiş adres**'i arayın.
2. Orijinali hala çalışırken [Birleştirilmiş makinede oturum açın](#sign-in-on-the-joined-machine) sahibi olarak. Devralmayı imzalayacak terminale güvenin. Harekete uyması gereken her makinede, **Ayarlar** > **Cihazlar ve güven**'teki imza tarayıcısına ve terminalin `v`'ten parmak izine karşı `agora node trust --from-hub`'i kontrol edin. Sadece doğruladığınız cihazlara güvenin.
3. Beklemede olun, `agora status` komutunu çalıştırın. Bu yerel kontrol, Agora’ya erişilemeyen durumlarda da işler. Aynı epoch ve kayıt numarasına sahip **Kaydedilen adres** ve **Bekleme kopyası: takip ediliyor** ile komitlenmiş pozisyonu kontrol edin. Son komutun yaşını kontrol edin. Eski bir komut da değişiklik olmadığını belirtmektedir. Bu kontroller, her sonraki değişikliğin kopyaya ulaşmış olduğunu kanıtlamaz.

Makine, izin verdiğinizde cihazın imzasını kontrol ederek kopyasını silmeden önce siler. Agora makineyi kaldırır ya da başka bir nedenle reddederse, makine kopyayı korur ve `agora status` ve `agora doctor` komutları nedeniyle bunu açıklar. `agora hub standby disable` komutu ile kopyayı saklamayı durdurabilir ve son kopyanın nerede olduğunu görebilirsiniz. `agora hub standby disable --delete-copy` komutu, silmeden önce onay ister.

Eğer stand by sürecini kendi yönetiyorsanız, `agora hub standby run` komutu ön plana çıkarır. Stand by hizmetinin zaten çalışıyorsa bu komutu atlayın.

### Katılan makinede oturum açma

Bu makinede terminal istemci, altyapı geçişi yapar. Yeni bir makinede, `agora tui` yalnızca bağlanma noktasını sormaktadır.

1. Agora'nız çalıştırılan makinede, sahip olarak `agora hub login` komutunu çalıştırın. Tek kez giriş kodunu gizli tutun.
2. Birlikte katılan makinede, katıldığınız adresi HOST:PORT ile değiştirin, FILE'ı CA sertifikasının kopyasını (normalde `~/.agora/link/ca.pem`) ile değiştirin ve CODE'yu o giriş kodu ile değiştirin. `agora tui --hub HOST:PORT --ca FILE --code CODE` komutunu çalıştırın. Sorgulandığında ekran şifresini girin.
3. `v` tuşuna basarak bu terminalin imzasını okuyun, ardından `q` tuşuna basarak çıkın. Aynı makinede `agora node trust --from-hub` komutunu çalıştırın. Adım 4'te belirtildiği gibi imzaları karşılaştırın. Listede doğrulayamadığınız bir cihaz varsa, `n` cevabını verin. Sadece bu terminali güvenmek istiyorsanız, doğruladığınız değeri FINGERPRINT'a yazıp `agora node trust --from-hub --yes --fingerprint FINGERPRINT` komutunu çalıştırın.

### Agora’nın çalıştığı makineyi kaybederseniz

Kopya saklanan makinede, `agora tui` ile sahibi olarak giriş yapan bir terminalde:
```
agora hub takeover --from-standby --listen ADDRESS:PORT
```
Standby'nın kendi ağ adresi ve portu kullanın, örneğin `192.168.2.50:7443`. Eski hub'ı devre dışı bırakın, girişte başlatılan herhangi hizmeti de dahil edin. Komut, kopya son kez sizin Agora ile iletişim kurduğunda ne zaman ve kaç güncelleme kaybettiğini gösterir. İlgili işlemi yapmadan önce sorar. Kopya, son konuşmalarından sonra Agora tarafından kaydedilen daha fazla güncelleme kaybı olabilir. Hayır seçerseniz, makine hâlâ sizin Agora’ya bağlı kalır.

Bir takip olmadan geçiş (`--yes --old-hub NAME`) yapmak, `--accept-unknown-lag` seçeneğine ihtiyaç duyar. `--max-behind-positions N` seçeneği, bir kopya üzerindeki N pozisyonu aşan bir eksiklikle bilinen bir kopyayı reddeder. Eğer komut, kopyanın ne kadar geride olduğunu ölçemezse, takip olmadan geçiş reddedilir ve komutun bir terminalde çalıştırılması istenir. Eğer komut, kopyanın ne kadar geride olduğunu ölçemezse, faaliyet kaydı bunu belirtir.

Sadece Agora'nızı çalıştırdığınız makinenin kaybettiğinizde onay verin. Komut, bu makinenin hâlâ cevap verip vermediğini uyarmaktadır. Önceki makinenin adını girerek onay verin. Yer değiştirme hazırlanır ve son bekleme kopyası `standby/` klasörüne korunur. Eğer yer değiştirme hazır ancak bekleme kopyası başlatma sırasında kaldırılamıyorsa, yer değiştirme üzerinde `agora hub standby disable` komutunu çalıştırın ve kopyayı koruyun. Komutun çıktısını kullanarak hub'ı başlatın. Tamamlanmış bir altyapı geçişi tekrarlanmamalıdır. Betiklerde, çıkış kodu 0, tüm komutun başarılı olduğunu gösterir. Çıkış kodu 1, yer değiştirme hazır olmasına rağmen girişte temizlik başarısız olabilir anlamına gelir. Tekrar denemeden önce durdurun ve çıktıyı kontrol edin. Bir katılan makinede, yazılan adresi kullanarak `agora hub run --listen ADDRESS:PORT` komutunu çalıştırın. Terminali açık tutun ve yeniden başlatıldıktan sonra aynı komutu tekrar çalıştırın. Yer değiştirme üzerinde de imzalı kaydı takip edin, [dönüşüm adımları 2 ve 3](hub-operations.md#recover-from-an-export-after-losing-the-hub) gibi.

Başka makinelere yer değiştirme takip edilir. Komut, yeniden katılmak zorunda olan her makineyi listeler. Her makinede `agora status` komutunu kontrol ederek yer değiştirme ile bağlantı kurulup yeni epoch'un kontrolü yapılır. Eski tarayıcı sekmesi çevrim dışı kalabilir. Yeni adresi açın, yer değiştirme üzerinde `agora hub login` komutunu çalıştırın ve gerekirse kod ve ekran şifrenizle giriş yapın.

Eğer eski bilgisayar geri dönerse, onun hub'ını kapalı tutun. Eğer zaten başlamışsa, el ile yapılandırma için `agora down` komutunu çalıştırın veya giriş hizmetini durdurun. İlgili altyapı, altyapı geçişinin kanıtını alana kadar hâlâ eski durumu hizmet verir. Bağlanamayan veya eski hub'u doğrulayabilen ama yanıt beklemesi için zaman aşan makine, yaklaşık bir dakika sonra iki, dört ve beş dakika aralıklarla tekrar deneme yapar. Eski adreste sunucuyu doğrulayamazsa, en az bir saat bekler. 0.3.95 ve 0.3.96 sürümlerinde bile bağlantı başarısızlığı, deneme aralığını bir saat yapardı. Erişilemeyen bir makine, bildirim almayabilir. Sadece çalışan bir süreç, isteklerin hâlâ işlendiğini belirtmez. Eski bilgisayarda `agora hub record` komutu, hub'un indirildiğini ve önceki durumun nerede saklandığını söyler.

### Makinelerin otomatik olarak devralmasına izin verme

İki veya daha fazla makinede çalışan Agora örneğinin bir standby kopyasının bulunduğunda, Agora çalıştırırken makinenin kaybı durumunda sizin olmadan da devam edebilir. Bu ayar, `agora tui` ile sahip olarak giriş yaptığınız Agora çalıştırılan makinede açılan pencerede ya da terminal üzerinden yapılabilir:
```
agora hub record --takeover mac,gmktec --voter white --days 30
```
`--takeover` sonrasındaki makineler, ilk olanı ilk olarak alır. `--voter` sonrasındaki makineler sadece oy verir: şu anda sadece bir Windows makinesi oy verebilir. İzin, verdiğiniz gün sayısına kadar geçerlidir, en fazla 90 gün. Komut, listede bulunanları gösterir ve bittikten sonra, imza atmadan önce sorar (`--yes` ile sorulmaksızın imza atar). Her makine, son kez Agora başlatıldığında katıldığını belirtmelidir; eğer biri bu durumda değilse, tekrar bağlanana kadar bekleyin. `agora hub record` komutu, geçerli listeyi gösterir ve `agora hub record --takeover-off` komutu bu özelliği kapatır.

## Sorun giderme

| Gördüğünüz durum | Yapılacak işlem |
| --- | --- |
| `Error pair.closed: This Agora is not open for new machines right now. On the machine that runs it, run ...` | Katılımı yeniden açın (2. adım). En fazla 10 dakika açık kalır ve ilk makine katıldığında kapanır. |
| `Error pair.expired` veya zamanında onay verilmedi | Agora’nın çalıştığı makinede `agora pair status` çalıştırın. Katılım kapalıysa orada `agora pair open` çalıştırın. Yeni makinede `agora join` komutunu tekrarlayın ve yeni sayıları karşılaştırın. |
| `agora join` Agora’yı bulamıyor | Agora makinesinin adresini ve bağlantı noktasını verin. Örnek: `agora join 192.168.2.111:7443`. |
| `agora join`, `Connecting to ...` aşamasında takılıyor veya bağlanamıyor | İlk makinede `agora status` çalıştırın. Hub’ın çalıştığını, adres ve bağlantı noktasının girdiğiniz değerlerle eşleştiğini kontrol edin. Yalnızca yerel bağlantıları dinliyorsa 1. adıma bakın. Ardından ağı ve güvenlik duvarını denetleyin. |
| Parmak izi veya sayı eşleşmiyor | Hayır yanıtını verin veya **Reddet** seçeneğine basın. Ağınızda başka bir hizmet yanıt vermiş olabilir. Agora’nıza ait olduğunu bildiğiniz adresi kullanın. |
| `agora join` “Nothing was saved” mesajıyla sonlanıyor | Önceki mesajı okuyun. Sertifika doğrulanamadıysa her iki makinenin tarih ve saatini kontrol edin. Sertifikada girdiğiniz adres yoksa `agora pair open` çıktısındaki adresi kullanın veya hub makinesinde `agora --listen ADDRESS:PORT` çalıştırıp 1. adımdaki gibi yeniden başlatın. |
| Agora aynı adlı makineyi değiştirmek isteyip istemediğinizi soruyor (`A machine named "laptop" has already joined. Replace it?`) | Yalnızca aynı bilgisayarı yeniden kuruyorsanız evet deyin. Aksi halde `agora join ADDRESS --id OTHER-NAME` ile katılın. |
| Yeni makine **Çevrimdışı** görünüyor | Yeni makinede `agora status` ile hizmetin çalıştığını ve bağlantıyı kontrol edin, ardından `agora doctor` çalıştırın. macOS’ta yukarıdaki Yerel Ağ iznini denetleyin. |
| Makinede **Yeniden katılması gerekiyor** yazıyor | Makine çevrimdışıyken sertifikasının süresi dolmuştur. Hub makinesinde `agora hub code` çalıştırın. Yeniden katılacak makinede `agora node enroll --hub wss://HOST:PORT --ca CA_FILE --code CODE --id NAME` çalıştırın. Hub adresini, `ca.pem` dosyasının yerel yolunu, yeni kodu ve makinenin mevcut adını kullanın. Pencere doldurulmuş komutu gösterir. Makine yeniden başlatılmadan bir dakika içinde bağlanır. Ajanlar ve çalışmalar korunur. |
| `agora status`, Agora’nın bu makinenin sertifikasını kabul etmediğini söylüyor | Agora’ya erişilebiliyor ancak makinenin bir önceki satırdaki komutlarla yeniden katılması gerekiyor. |
| `agora hub standby enable`, Agora’nın zaten bu makinede çalıştığını söylüyor | Hazır yedeği Agora’ya katılmış başka bir makinede etkinleştirin. İlk makineyi kaybederseniz diğer makinedeki kopya korunur. |
| `agora status`, Agora’nın hazır yedek sunmadığını söylüyor | Agora’nın çalıştığı makinede `agora hub standby allow NAME` çalıştırın. Kod `hub.standby_schema` ise hazır yedeğin bulunduğu makinede Agora’yı güncelleyin. |
