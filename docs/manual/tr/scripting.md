# Ajanları kabuk betikleriyle yönetme

Agora her makinede bir **yerel hizmet** çalıştırır. Bu hizmet klasörlerde **ajanları** (kodlama araçlarını) başlatır ve çalışır durumda tutar.
Buradaki komutlar makinenizdeki yerel hizmete Agora klasöründeki (`$AGORA_HOME`, tanımlı değilse `~/.agora`) `node.sock` denetim soketinden ulaşır.
Bu seçeneği destekleyen komutlarda `--socket PATH` kullanabilirsiniz. Örneğin `agora agent list --socket PATH` komutunu çalıştırabilirsiniz.
`agora status` makinede yapılandırılmış hizmetleri denetler. `wing` aynı programı çalıştırır; `wing run`, `agora wing run` komutudur. Güncellemeden sonra `wing` komutu yoksa terminalde bir kez daha `agora update` çalıştırın. Eski `node` sözcüğü `wing` için kalıcı takma addır: `agora node run` ile `agora wing run` aynı komutu çalıştırır.

Denetim soketini yalnızca kendi kullanıcı hesabınızla kendi kabuğunuzdan kullanabilirsiniz. Kısıtlı ajanlar bu soketi açamaz.
Agora içindeki bir ajan diğer ajanlarla Mesh araçları üzerinden konuşur. Ayrıntılar için `agora manual mesh` komutunu çalıştırın.

## PowerShell’de bozuk görünen harfler

Türkçe harfler ekranda doğru göründüğü hâlde `agora status` çıktısını `Set-Content -Encoding utf8 out.txt` komutuna
aktarınca bozuluyorsa aynı PowerShell oturumunda `[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)` çalıştırıp
yeniden deneyin. Agora UTF-8 yazar. PowerShell, 857 ve 1254 kod sayfalarında bu çıktıyı farklı bir kodlamayla okuyabilir.
Windows PowerShell 5.1’de `agora status` çıktısını `> out.txt` ile dosyaya yazmak da bundan etkilenir.

## Git Bash’te kaybolan tuş

Windows’ta Git for Windows’un etkileşimli kabuğu (Git Bash, `sh`), penceresinin boyutu değiştikten sonra yazdığınız ilk tuşu kaybedebilir.
Tuşu Agora değil, Git Bash’in kendisi düşürür: arada Agora’ya ait hiçbir şey olmadan doğrudan bir terminale yazıldığında yaklaşık her dört
boyut değişikliğinden birinde ilk tuşu kaybetti; `cmd.exe` ve Agora’nın kendi yolu hiçbir tuş kaybetmedi. Bir komut ilk harfi eksik
olduğu için başarısız olursa yeniden yazın.

Önceden eklenen bir makinede hizmet, oturum açtığınızda kendiliğinden başlamayabilir. Kendiliğinden başlamasını istiyorsanız `agora status` veya `agora doctor` ile kontrol edin; kurulum eksikse o makinede `agora service install` çalıştırın.

## Mevcut hizmetler ve ajanlar

```sh
agora status
agora agent kinds
agora agent list
```

- `agora status` bu makinede `agora` ile kurulan Agora’nın ve yerel hizmetin çalışıp çalışmadığını gösterir.
  Olağan adresinde elle başlattığınız Agora’yı ve bu makinedeki olağan klasöründe başlattığınız yerel hizmeti de algılayabilir.
  Hem makinenin gerçekten bağlı olduğu Agora adresini hem de ayarlı adresi belirtir; değiştirmek için yeniden başlatma gerekiyorsa bunu söyler.
- `agora agent kinds` yerel hizmetin başlatabildiği her tür için `KIND<TAB>NAME<TAB>FOUND` biçiminde bir satır yazdırır. FOUND, `installed` veya `missing` olur.
  Dördüncü bir sütun gelebilir: ajanı ilk başlatmada indirilen kurulu bir türde `downloads` (bu makinede yalnızca `npx` gibi bir paket
  çalıştırıcı vardır), eksik bir türde ise programın bulunduğu, `PATH` dışındaki klasör.
- `agora agent list` her ajan için `AGENT_ID<TAB>KIND<TAB>STATE<TAB>RUN` biçiminde bir satır yazdırır. RUN, `running` veya `stopped` olur.
  Yerel hizmet yeniden başladığında kesintiye uğradığını saptadığı ajanların dördüncü sütununda `interrupted`, beşincisinde `still-running`, `resume` veya `start-again` görünür. Hiç ajan yoksa boş çıktı yerine bir cümle yazdırır; bir betik ikisini ayırmak için satırda sekme olup olmadığına bakar.
- Durum değerleri `working`, `blocked` (sizi bekliyor), `idle`, `done` ve `unknown` olabilir.

## Pencerede ilk mesaj

Sohbet ajanına isteğinizi yazıp **Gönder** düğmesine basın. Terminalde önce oturum açma işlemini tamamlayın ve
boş giriş kutusunu bekleyin. Sohbet görünümü olan bir ajan için ilk mesajı kaydetmek üzere **Ayarlar → Yardımcılar** bölümünü açın.
Yardımcının yanındaki **Düzenle** düğmesine, yerleşik bir yardımcı için **Kopyala** düğmesine basın. **İlk mesaj** alanını doldurup **Kaydet** düğmesine basın.
Komut paletinde **Yardımcı başlat** varsayılan yardımcıyı başlatır. Başka bir yardımcı için adını aratıp **AD başlat** seçeneğini kullanın.

- Bu pencereyi açık tutun. Birkaç saniye sonra ajanın bölmesinde ve kendi sayfasında mesajın beklediğini görürsünüz.
  Pencere ajanın hazır olması için en fazla beş dakika bekler.
- Mesaj gönderilmediyse metni kopyalayabilirsiniz. **Yeniden gönder** çalışan ajana mesajı göndermeyi tekrar dener.
  **Bu kopyayı kaldır** metni bu pencereden siler.
- Mesajın tamamı veya bir kısmı ajana ulaşmış olabilirse önce terminali veya konuşmayı kontrol edin. Bu durumda
  yeniden gönderme düğmesi görünmez. Pencereyi yenilemeden veya kapatmadan önce gereken metni kopyalayın.

Henüz iş vermediğiniz bir terminal ajanının ilk turunu proje liderinin doğrudan mesajı başlatabilir. Koşullar için
`agora manual mesh` komutunu çalıştırın.

## Başlatma, talimat gönderme, bekleme ve durdurma

```sh
agora agent start codex --cwd /home/me/src/app
agora agent start claude-code --cwd /home/me/src/app --worktree --setting effort=high
agora agent start codex --cwd /home/me/src/app --option skip-permissions --prompt "fix the failing test"
agora agent prompt agent-1 "fix the failing test" --wait --timeout 600
agora agent wait agent-1 --until blocked,idle --timeout 60
agora agent stop agent-1
agora agent resume agent-1
agora agent resume agent-1 --again
```

- `agora agent start KIND` ajanı `--cwd` ile belirttiğiniz klasörde başlatır. Varsayılan konum geçerli klasördür.
  `--worktree` bu klasör için yeni bir Git çalışma ağacı açar. `--setting ID=VALUE` ile ajan türünün tanımladığı bir başlangıç ayarını (örneğin `model` veya `effort`) belirleyin.
  Yerel hizmet tanımsız ayarları reddeder. `--option ID` ile türün tanımladığı bir başlangıç seçeneğini kullanabilirsiniz.
  Örneğin `skip-permissions` ajanı size sormadan işlem yapacak şekilde başlatır. Komut satırında bunu belirtmeniz onay sayılır.
  Makinenin `skip_permissions` ilkesi yine geçerlidir. `forbid` seçeneği reddeder, `confined_only` yalnızca kısıtlı ajanlara izin verir.
  `--prompt TEXT` ajan hazır olduğunda ilk talimatı gönderir. En fazla 2 dakika bekler ve beklerken stderr üzerinden bilgi verir.
  Komut yeni ajanın kimliğini bir cümle içinde gösterir. Kimliği veri olarak almak için `agora agent list` kullanın.
  Ajan başlar ama ilk talimat gönderilemezse komut yine 0 ile çıkar, stderr üzerinden nedeni ve ajanı bildirir.
  İkinci bir ajan başlatmayın. Önce konuşmayı ve terminali kontrol edin. Metnin bir bölümü giriş kutusundaysa orada
  tamamlayın. Yalnızca mesaj ulaşmadıysa ve kutu boşsa `agora agent prompt` kullanın.
- `agora agent prompt AGENT_ID TEXT` metni ajana bir sonraki talimat olarak gönderir. `--wait` ile ajan `working` durumundan çıkana kadar bekler.
  Ajan `blocked` durumundaysa talimat gönderilmez ve komut 6 ile çıkar. Örneğin terminal ajanının sorusuna yanıt yazmak için `--force` ile yine de gönderebilirsiniz.
- `agora agent wait AGENT_ID` ajan `--until` ile belirttiğiniz durumlardan birine (`working`, `blocked`, `idle`, `done`) ulaşır ulaşmaz döner.
  `exited` yalnızca sürecin bitmesini bekler. `--until` belirtmezseniz `idle,done,blocked` kullanılır.
- Her iki komut da stdout üzerine `AGENT_ID<TAB>STATE` yazar. Süreç bittiğinde durum `exited` olur. Olağan dışı bir bitişin nedeni stderr üzerine yazılır.
- `agora agent stop AGENT_ID` ajanı ve süreç grubunu durdurur. Linux'ta iki saniye sonra ajanın kapsamında kalan
  yardımcı süreçler, `setsid` veya `nohup` ile başlatılmış olsalar bile varsayılan olarak sonlandırılır.
  WrongStack ve WrongStack ACP başka istemcilere hizmet veren yardımcıları korumak için bu son adımı atlar.
  Bu durumda yalnızca durdurulan ajana hizmet eden, süreç grubundan ayrılmış bir yardımcı da çalışmaya devam edebilir.
  Paylaşılan yardımcıları ajanın kapsamı dışında, ayrı bir birimde çalıştırın. Windows'ta iş nesnesindeki tüm süreçler
  her durumda sonlandırılır. macOS'ta Linux'a özgü bu ek temizlik adımı yoktur.
  Hizmet zorla kapatıldığında ajan hâlâ çalışıyorsa Durdur, elle sonlandıracağınız süreci adlandırabilir.
- Terminal istemcisinde yardımcı başlatmış bir ajanı durdururken yardımcıların da durdurulup durdurulmayacağı sorulur.
  Çalışmaya devam etmeleri için 30 saniye içinde küçük harfle `n` tuşuna basın. Başka bir tuşa basarsanız veya yanıt vermezseniz onlar da durdurulur.
- `agora agent resume AGENT_ID` ajanın son konuşmasını aynı klasörde sürdürür. `--again` ile orada yeni bir konuşma başlatabilirsiniz. Kendinizin durdurduğu bir ajanı da, makine onu tuttuğu sürece (14 gün) geri getirir.
- `agora agent pause --all` bu makineyi yeniden başlatmaya hazırlar. Kimlerin duraklatılacağını gösterir, onay ister, ajanlara
  işlerini kaydetmelerini söyler ve hepsi hazır olunca durdurur. `--project ID` aynısını tek bir proje için yapar. Ajanların 5 dakikası
  vardır; `--minutes N` ile (en fazla 120) değiştirebilirsiniz. Süre dolduğunda hazır olmayan varsa daha beklemeyi, yine de
  durdurmayı veya iptal etmeyi sorar. `--yes` yalnızca ilk soruyu atlar. Terminal yoksa bu soru başka yerden yanıt bekler ve bir saat
  sonra duraklatma iptal edilir. Komut yalnızca her ajan duraklatıldığında 0 ile biter.
- `agora agent resume --paused`, diğer projelerdekiler dahil bu makinedeki tüm duraklatılmış ajanların sürdürülmesini ister.
  Hangilerinin yeniden başladığını `agora agent list` ile kontrol edin. Duraklatırken
  `--after-restart go-on` verirseniz Agora yeniden çalışınca kendiliklerinden devam ederler. Pencerede aynısı
  makinenin **Güncellemeler** sekmesindedir: **Tüm ajanları duraklat…**.

`--cwd` için bu makinede açabildiğiniz bir klasör belirtin. Desteklenen her `--setting` kimliğini yalnızca bir kez
kullanın. Talimat gönderirken `--wait --timeout 120` yanıtı en fazla 120 saniye bekler. Beklemeyecekseniz `--timeout`
seçeneğini kullanmayın. Çalışma alanlarını temizlerken süreyi birimiyle yazın. Örneğin `--older-than 7d`, `12h` veya `30m`.

Klasörü Git deposuna dönüştürseniz de konuşmayı sürdürebilirsiniz. Aynı kök commit’e sahip bir depoya ilk uzak adresi
eklediğinizde de konuşma sürer. Ajan ilk projesinde kalır. Aynı klasörde yeni bir ajan başlatırsanız deponun projesini
kullanır. Kök commit veya mevcut uzak adres değişirse o klasörde yeni bir ajan başlatın.

Yerel hizmet yeniden başladıktan sonra, üst ajanı çalışmadığı için geri dönemeyen bir yardımcı ajan aynı üst ajanı bekler. Üst ajan yeniden başlamadan sonraki bir saat içinde başlatılır veya sürdürülürse yerel hizmet yardımcıyı geçerli sürdürme ilkesiyle bir kez daha dener.

Yeniden başlatma sonrasında bir ajan geri dönmediyse penceredeki satırına bakın. Makine nedenini bildiriyorsa orada
başlatma girişiminin başarısız olduğunu, sürdürülecek bir konuşma kalmadığını ya da kararın size bırakıldığını
görebilirsiniz. **Devam et** konuşmayı sürdürür. **Yeniden başlat** aynı klasörde yeni bir konuşma açar.

Makinedeki tüm terminaller kullanılıyorsa yeni ajan başlatma komutu bunu bildirir. Bir terminali boşaltın veya başka bir programın bitmesini bekleyin; macOS genelinde en fazla 511 terminal açılabilir.

Yerel hizmet çalıştığı hâlde yanıt vermiyorsa komutlar en fazla 15 saniye bekleyip bunu bildirir. `agora down` hizmeti durduramazsa elle sonlandırılacak süreci adlandırır.

`prompt --wait` ve `wait` komutlarının çıkış kodları aşağıdadır.

| Kod | Anlamı |
| --- | --- |
| 0 | Durum idle veya done oldu ya da `--until` ile istendiyse working oldu. Bekleme blocked durumunda biterse 3, exited durumunda biterse 4 döner; `--until` ile istendiğinde de böyledir |
| 1 | Yerel hizmet yok, ajan bilinmiyor veya yerel hizmet isteği reddetti |
| 2 | Komut hatalı kullanıldı |
| 3 | blocked, ajan sizi bekliyor |
| 4 | exited, ajan durdu, çöktü, yeniden başladı, kesintiye uğradı veya listeden çıktı |
| 5 | `--timeout` süresi doldu |
| 6 | Ajan sizi beklediğinden talimat gönderilmedi |

## Çalışan bir terminale bağlanma

Ajanın bulunduğu makinede `agora agent list` komutunu çalıştırın. Etkileşimli bir terminalde çalışan terminal ajanının kimliğiyle
`agora terminal attach AGENT_ID` komutunu çalıştırın. Ajanın terminali sizinkiyle aynı boyuta gelir. Bastığınız tuşlar ajana gider.
Ajanı çalışır durumda bırakarak ayrılmak için Ctrl+] tuşlarına basın.
Pencerede önceki çıktılarda arama yapmak için docs/guides/add-an-agent.md içindeki “Read a running terminal agent's conversation” bölümüne bakın.

Web penceresinde izin beklerken yazdıklarınız ayrılan alana sığmazsa yalnızca baştaki bölüm saklanır. İzin geldikten
sonra eksik kısmı yazmadan önce terminali kontrol edin.

## Kayıtlı sohbet geçmişini silme

**Bu işlem seçtiğiniz veri klasöründe bu makinedeki tüm ajanların kayıtlı sohbetlerini siler.**
`agora history purge` komutunu yalnızca hepsini silmek istiyorsanız kullanın. Varsayılan konum `agora manual files` ile açıklanan klasörün altındaki `data/transcripts` klasörüdür.
Yerel hizmeti `agora wing run --data DIR` ile başlattıysanız `agora history purge --data DIR` komutunda aynı klasörü kullanın.
Çalışan yerel hizmet sonraki mesajları yeniden kaydedebilir.

## Tüm değişiklikleri izleme

```sh
agora events --json --agent agent-1
agora events --json
```

`agora events` açılışta her ajan için bir satır (`present`), ardından her değişiklik için bir satır yazdırır.
Değişiklikler `added`, `state`, `exited`, `running`, `restarted`, `interrupted` veya `removed` olabilir.
`--json` ile her satır `event`, `agent_id`, `kind`, `state`, `running`, `restarts`, `time_ms` ve `state` olayında ayrıca `previous` alanını içeren bir nesnedir.
Komut durdurana kadar çalışır. Yerel hizmet kapanırsa 1, çıktıyı okuyan süreç kapanırsa 0 ile çıkar.
Okuyanın kapandığını bir sonraki satırda fark eder: çıktısı `head -1` komutuna verilirse bir satır yazdırır ve sonraki değişiklikte biter.

## Bilmeniz gerekenler

- Bu komutlar 200 ms aralıklarla yerel hizmetten ajan listesini alır. Daha kısa süren durumlar gözden kaçabilir. `events` satırlarında sıra numarası yoktur.
- Talimattan sonra önceki durumunu göstermeye devam eden ajan 5 saniye sonra işini bitirmiş sayılır.
  Durumu belirlenemeyen (`unknown`) ajan için durum anlaşılana kadar beklenir. Bu durumda `--timeout` ile süre sınırı koyun.
- Kimlikler, durumlar ve yukarıdaki sütunlar sabittir. Cümlelerin dili sırasıyla `AGORA_LANG`, `LC_ALL`, `LC_MESSAGES` ve `LANG` ile belirlenir.
  İngilizce için `AGORA_LANG=en` kullanın.
- Ajan isteklerini komutla yanıtlayamazsınız. Güvendiğiniz bir cihazda **İzin ver** veya **Reddet** seçeneğini kullanın.

Başka bir ajanın başlattığı yardımcı, Agora hemen ardından yeniden başlasa da hesabını korur.

## Diğer komutlar

```sh
agora doctor
agora agent explain claude-code --file screen.txt --size 120x40
agora manual files
```

- `agora doctor` makinenizdeki terminalleri, Git’i, veri klasörünü, yerel hizmeti, ajan türlerini, ilke dosyasını ve sertifikaları denetler.
- `agora agent explain KIND --file SCREEN` kaydedilen terminal ekranını yeniden işler. Ajan türünün tanım dosyasındaki hangi kuralın durumu belirlediğini
  ve diğer kuralların neden eşleşmediğini gösterir. Yerel hizmet gerektirmez.
- Komut listesi için `agora --help` çalıştırın. Bir komutun kullanımını görmek için adının sonuna `--help` ekleyin (örneğin `agora join --help`).
  Bilinmeyen komut `agora --help` adresini gösterir ve 2 ile çıkar; bilinen komuta verilen geçersiz argümanlar kullanımını stderr üzerinden
  gösterir ve 2 ile çıkar. `agora agent prompt --help` kullanımını stdout üzerinden gösterir ve 0 ile çıkar.
  Ajan kimliğinden sonra yazılan `--help` ve `-h` ise ajana gönderilen talimat metnidir.

## Örnek

Bir ajana görev vermek ve sonucuna göre işlem yapmak için bu örneği kullanabilirsiniz.

PowerShell’de çıkış kodu için `$LASTEXITCODE` kullanın. `$?` yalnızca komutun başarılı olup olmadığını gösterir.

```powershell
agora agent prompt agent-1 "run the tests and fix what fails" --wait --timeout 1800
switch ($LASTEXITCODE) {
    0 { "Tamamlandı." }
    3 { "Ajanın size ihtiyacı var." }
    5 { "30 dakikalık bekleme süresi doldu." }
    default { "Yukarıdaki iletiye bakın." }
}
```

Bash veya sh kullanıyorsanız bu örneği çalıştırın.

```sh
rc=0
agora agent prompt agent-1 "run the tests and fix what fails" --wait --timeout 1800 || rc=$?
case $rc in
  0) echo "done" ;;
  3) echo "it needs you" ;;
  5) echo "still working after 30 minutes" ;;
  *) echo "see the message above" ;;
esac
```
