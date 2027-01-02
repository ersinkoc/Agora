# Komut satırı çıktısı. Makine tarafından okunan veriler (kimlikler, durumlar, yollar) olduğu gibi yazılır; yalnızca cümleler burada.

cli-usage =
    Kullanım:
      agora [--ui tui|web|desktop|none [--save]] [--resume ask|auto [--save]] [--listen ADRES]
      agora web
      agora desktop
      agora status [--data KLASÖR]
      agora down [--agents]
      agora service install|remove|status
      agora confinement enable-namespaces [PROGRAM] | disable-namespaces | prepare-folder YOL [--undo] | forget-programs [--data KLASÖR]
      agora wing run [--socket YOL] [--manifests KLASÖR] [--project YOL]... [--data KLASÖR] [--worktrees KLASÖR] [--resume auto] [--max-agents SAYI]
      agora wing trust-alternates YOL [--untrust] [--data KLASÖR] [--socket YOL]
      agora agent start TÜR [--cwd YOL] [--worktree] [--project AD] [--name AD] [--setting KİMLİK=DEĞER]... [--option KİMLİK]... [--prompt METİN] [--accept-project-id-change] [--socket YOL]
      agora project init [--cwd YOL] [--socket YOL]
      agora agent stop AJAN_KİMLİĞİ [--socket YOL]
      agora agent prompt AJAN_KİMLİĞİ METİN... [--wait [--timeout SANİYE]] [--force] [--socket YOL]
      agora agent wait AJAN_KİMLİĞİ [--until working|blocked|idle|done|exited[,...]] [--timeout SANİYE] [--socket YOL]
      agora events [--agent AJAN_KİMLİĞİ] [--json] [--socket YOL]
      agora agent pause --all|--project KİMLİK|--cancel DURAKLATMA [--minutes N] [--after-restart go-on|wait] [--yes] [--socket YOL]
      agora agent resume AJAN_KİMLİĞİ [--again] [--socket YOL]
      agora agent resume --paused [--socket YOL]
      agora agent list [--socket YOL] [--data KLASÖR]
      agora agent standby AJAN_KİMLİĞİ on|off | show [--data KLASÖR]
      agora agent kinds [--socket YOL]
      agora agent explain TÜR --file EKRAN [--size SÜTUNxSATIR] [--manifests KLASÖR] [--data KLASÖR]
      agora open-url ADRES
      agora terminal attach AJAN_KİMLİĞİ [--socket YOL]
      agora wing stdio [--socket YOL]
      agora mesh stdio --socket YOL
      agora hub run [--listen ADRES] [--hub-dir KLASÖR] [--name SUNUCU]... [--web KLASÖR] [--metrics] [--preview-ports İLK-SON]
      agora hub code [--hub-dir KLASÖR]
      agora hub fingerprint [--hub-dir KLASÖR]
      agora hub ca [YOL] [--hub-dir KLASÖR]
      agora hub token list | rotate [--hub-dir KLASÖR]
      agora hub user add AD [--role owner|member|viewer] | list | role KİMLİK ROL | remove KİMLİK | login KİMLİK [--hub-dir KLASÖR]
      agora hub user projects | grant|revoke KİMLİK MAKİNE/PROJE | grant|revoke KİMLİK MAKİNE KLASÖR [--hub-dir KLASÖR]
      agora hub broadcast [--project KİMLİK]… [--machine KİMLİK]… [--kind TÜR]… [--wake] [--keep 1h] [--hub-dir KLASÖR] [METİN]
      agora hub fleet on|off|status [--hub-dir KLASÖR]
      agora hub remote-helpers on|off|status [--hub-dir KLASÖR]
      agora hub task-review enable PROJE_KİMLİĞİ [--hub-dir KLASÖR]
      agora hub task-review notify-parent PROJE_KİMLİĞİ [--hub-dir KLASÖR]
      agora hub plugin add DOSYA|list|remove KİMLİK [--hub-dir KLASÖR]
      agora hub audit export [--since MS] [--who KİMLİK] [--hub-dir KLASÖR]
      agora hub audit verify [SIRA:HEX] [--allow-unlinked] [--hub-dir KLASÖR]
      agora hub standby allow|withdraw MAKİNE | list [--hub-dir KLASÖR] | run | enable | disable [--delete-copy [--yes]]
      agora hub metrics-token create AD [--expires GÜN] | list | revoke AD [--hub-dir KLASÖR]
      agora hub ssh install AD [--yes] [--unsigned] [--release-url URL] [--hub-dir KLASÖR]
      agora hub login [--hub-dir KLASÖR]
      agora password set|clear|status [--hub-dir KLASÖR]
      agora remote tailscale [--serve] [--port N] | status | off [--hub-dir KLASÖR]
      agora remote proxy --trust-header AD --host AD... [--proxy-addr IP]... [--hub-dir KLASÖR]
      agora hub notify [--ntfy URL | --webhook URL | --test] [--hub-dir KLASÖR]
      agora hub prices update [--url URL] | set MODEL GİRİŞ ÇIKIŞ [ÖNBELLEK_OKUMA [ÖNBELLEK_YAZMA]] | unset MODEL [--hub-dir KLASÖR]
      agora hub prices auto on [--url URL] | auto off | show [--hub-dir KLASÖR]
      agora hub themes on|off|status | update [--url URL] [--hub-dir KLASÖR]
      agora hub plugins on|off|status | update [--url URL] | key set DOSYA | install KİMLİK [--yes] | upgrade KİMLİK [--yes] [--hub-dir KLASÖR]
      agora hub ssh [add AD HEDEF [--port N]] [--hub-dir KLASÖR]
      agora hub backup [DOSYA] [--keep N] [--hub-dir KLASÖR]
      agora hub restore DOSYA [--hub-dir KLASÖR]
      agora hub export DOSYA [--hub-dir KLASÖR]
      agora hub record [--takeover-off | --takeover MAKİNE[,…] [--voter MAKİNE[,…]] --days N [--yes]] [--hub-dir KLASÖR]
      agora hub takeover --from DOSYA [--listen ADRES] [--name AD]... [--replace] [--yes --old-hub AD] [--hub-dir KLASÖR]
      agora hub takeover --from-standby [--listen ADRES] [--name AD]... [--yes --old-hub AD [--max-behind-positions N] [--accept-unknown-lag]] [--hub-dir KLASÖR]
      agora wing follow DOSYA [--yes --fingerprint PARMAK_İZİ] [--data KLASÖR]
      agora hub import DOSYA [--replace] [--hub-dir KLASÖR]
      agora hub machines [forget AD | forget --old] [--refuse-return] [--yes] [--hub-dir KLASÖR]
      agora hub machines rename KİMLİK "Ad" [--hub-dir KLASÖR]   (boş ad yeniden ana makine adını gösterir)
      agora hub folders [--machine KİMLİK] | forget --machine KİMLİK YOL [--yes] [--hub-dir KLASÖR]
      agora hub devices [forget CİHAZ_KİMLİĞİ] [--hub-dir KLASÖR]
      agora hub releases add SÜRÜM [--channel stable|preview] [--release-url URL] [--release-key DOSYA] | list | remove SÜRÜM [--hub-dir KLASÖR]
      agora pair open [--minutes N] | close | status [--hub-dir KLASÖR]
      agora team show PROJE_KİMLİĞİ [--json] | lead PROJE_KİMLİĞİ MAKİNE/AJAN_KİMLİĞİ | role PROJE_KİMLİĞİ MAKİNE/AJAN_KİMLİĞİ ROL | unbind PROJE_KİMLİĞİ MAKİNE/AJAN_KİMLİĞİ [--hub-dir KLASÖR]
      agora team grant PROJE_KİMLİĞİ [--hours N] [--actions EYLEM,...] [--include-skip-permissions] | grant PROJE_KİMLİĞİ end [--hub-dir KLASÖR]   (Varsayılan eylemler create,give. Ayrıca take_back_stale ve move_on_quota seçilebilir. move_on_quota ile lider, kota dolduğunda görevi ara kayıttan projenin başka bir ajanına devredebilir.)
      agora team reset-kept PROJE_KİMLİĞİ [--data KLASÖR]
      agora quota project PROJE_KİMLİĞİ [--share on|off [--route ROTA]... [--no-routes]] | group set MAKİNE TÜR GRUP [--account KİMLİK] | group clear MAKİNE TÜR [--account KİMLİK] [--hub-dir KLASÖR]
      agora quota show [--project PROJE_KİMLİĞİ] [--hub-dir KLASÖR]
      agora task advice GÖREV_KİMLİĞİ --project PROJE_KİMLİĞİ [--board MAKİNE] [--kind TÜR] [--role ROL] [--hub-dir KLASÖR]
      agora task checkpoint GÖREV_KİMLİĞİ --project PROJE_KİMLİĞİ [--board MAKİNE] [--hub-dir KLASÖR]
      agora task transfer GÖREV_KİMLİĞİ --project PROJE_KİMLİĞİ --to MAKİNE/AJAN_KİMLİĞİ [--board MAKİNE] [--id HEX --claim N] [--hub-dir KLASÖR]
      agora task take-back GÖREV_KİMLİĞİ --project PROJE_KİMLİĞİ [--board MAKİNE] [--claim N] [--hub-dir KLASÖR]
      agora join [ADRES] [--id AD] [--yes --fingerprint PARMAK_İZİ]... [--include-others] [--replace] [--data KLASÖR]
      agora wing enroll --hub URL --ca DOSYA|- --code KOD|- --id AD [--yes --fingerprint PARMAK_İZİ]... [--include-others] [--replace]
      agora panel
      agora wing trust CİHAZ_KİMLİĞİ AÇIK_ANAHTAR_HEX [--data KLASÖR]
      agora wing trust --from-hub [--yes --fingerprint PARMAK_İZİ]... [--include-others] [--replace] [--data KLASÖR]
      agora wing untrust CİHAZ_KİMLİĞİ [--data KLASÖR]
      agora wing typing ask | free | status [--data KLASÖR]
      agora wing message-tools ask | allow | status [--data KLASÖR]
      agora wing flow status | off | give | give_and_check [--data KLASÖR]
      agora wing secret set AD | list | remove AD [--data KLASÖR]
      agora wing reset-buffer [--data KLASÖR]
      agora wing account add TÜR ETİKET | list | use TÜR KİMLİK|default | status KİMLİK | login KİMLİK | trust KİMLİK | remove KİMLİK [--data KLASÖR] [--manifests KLASÖR]
      agora history purge [--data KLASÖR]
      agora workspaces [--data KLASÖR] [--worktrees KLASÖR] [--socket YOL]
      agora workspaces clean [--older-than 7d] [--dry-run] [--data KLASÖR] [--worktrees KLASÖR] [--socket YOL]
      agora tui [--hub ADRES:PORT --ca DOSYA --code KOD] [--hub-dir KLASÖR]
      agora update [--check] [--version X] [--release-url URL] [--release-key DOSYA] [--unsigned]
      agora adapter install AD [--registry URL] [--root-key DOSYA] [--yes] [--manifests KLASÖR] | update [AD] [--manifests KLASÖR] | list | remove AD [--manifests KLASÖR]
      agora agent install AD --list DOSYA [--root-key HEX|DOSYA] [--go-back]
      agora agent source add DOSYA
      agora wing github forget EYLEM [--data KLASÖR] | connect [--project AD|YOL] | disconnect [--project AD|YOL] | post-commit [--data KLASÖR]
      `agora node …`, `agora wing …` komutunun önceki adıdır; ikisi de her zaman çalışır.
      agora plugin new KİMLİK [KLASÖR] | check KLASÖR|DOSYA | pack KLASÖR [--out DOSYA] [--write-hashes] [--watch]
      agora doctor [--data KLASÖR] [--manifests KLASÖR] [--socket YOL] [--hub-dir KLASÖR] [--release-url URL]
      agora manifests older [--json] [--manifests KLASÖR] | set-aside TÜR [--manifests KLASÖR]
      agora manual [KONU] [--json]
cli-node-listening = Yerel hizmet çalışıyor. Denetim soketi: { $socket }
cli-node-link-custom-data = Yerel hizmet Agora'nızın bağlantı ayarlarını { $dir } konumundan okuyor.
cli-node-events-set-aside = Bu makine { $node_id } olarak bağlanmadan önce ({ $old_id } adıyla) kaydedilen olaylar bir kenara ayrıldı ve Agora'ya gönderilmeyecek: { $path }
cli-node-project-missing = { $path } proje klasörü commit'i olan bir git çalışma kopyası değil ya da git onun için yanıt vermedi; bu yüzden yerel hizmet onsuz çalışıyor ve orada hiçbir ajan başlamıyor. Klasörü geri koyun (ya da ilk commit'ini yapın) veya onu proje olarak göstermeyi bırakın: bu makinenin machine.toml dosyasındaki `node_projects` ya da `--project`. `agora doctor` da aynısını söyler.
cli-agent-started = { $agent_id } ajanı { $worktree } klasöründe başlatıldı
cli-agent-stopped = { $agent_id } ajanı durduruldu
cli-pause-covers = { $count } ajan duraklatılacak:
cli-pause-row = { $agent_id }: konuşmasını sonra sürdürür
cli-pause-row-again = { $agent_id }: sürdürebileceği bir konuşma yok, yalnızca yeniden başlatılabilir
cli-pause-row-terminal = { $agent_id }: düz terminal, kapanır ve geri gelmez
cli-pause-row-jobs = { $agent_id }: { $count } arka plan işi biter ve yeniden başlatılmaz
cli-pause-row-prompts = { $agent_id }: kuyruğunda { $count } talimat bekliyor
cli-pause-row-helpers = { $agent_id }: başka makinelerdeki yardımcıları çalışmaya devam eder: { $helpers }
cli-pause-no-start = Agora bu makinede yeniden başlatmadan sonra kendiliğinden başlamayabilir. "agora" ile başlatın, sonra "agora agent resume --paused" çalıştırın.
cli-pause-none = Burada çalışan ajan yok, duraklatılacak bir şey de yok.
cli-pause-none-project = Burada { $project } projesinde çalışan ajan yok. Bu makinenin ajanlarını "agora agent list" gösterir.
cli-pause-go-on-refused = Ajanlar bu makine yeniden başlatıldıktan sonra kendiliğinden devam edemez, bu yüzden hiçbiri duraklatılmadı. --after-restart wait kullanın.
cli-pause-ask = Duraklatılsın mı? [e/H]
cli-pause-not-started = Hiçbir ajan duraklatılmadı.
cli-pause-needs-yes = Hiçbir ajan duraklatılmadı: soru sorulabilecek bir terminal yok. Sormadan duraklatmak için --yes ekleyin.
cli-pause-message = Bu makine yeniden başlatılacak. İşini kaydet, nerede kaldığını yaz ve yeni bir şeye başlama.
cli-pause-off-message = Duraklatma iptal edildi. Bu makine şimdi yeniden başlatılmıyor, işine devam et.
cli-pause-started = Ajanlara haber verildi, toparlanmak için { $minutes } dakikaları var. Ctrl+C yalnızca bu görüntüyü kapatır. Duraklatmayı iptal etmek için: agora agent pause --cancel { $pause_id }
cli-pause-wrapping-up = { $agent_id }: toparlıyor
cli-pause-ready = { $agent_id }: hazır
cli-pause-needs-you = { $agent_id }: sizi bekliyor; sorusunu yanıtlayın
cli-pause-paused = { $agent_id }: duraklatıldı
cli-pause-not-stopped = { $agent_id }: duraklatılmadı. Makineyi yeniden başlatmadan önce agora agent list ile ajanı ve yardımcılarını kontrol edin.
cli-pause-resumed = { $agent_id }: yeniden çalışıyor
cli-pause-late = Süre doldu ama henüz tüm ajanlar hazır değil.
cli-pause-late-ask = b = 5 dakika daha bekle, d = yine de durdur, i = iptal et:
cli-pause-late-elsewhere = Soru sorulabilecek bir terminal yok. Duraklatma bir yanıt bekliyor ve bir saat sonra iptal edilir. Şimdi iptal etmek için: agora agent pause --cancel { $pause_id }
cli-pause-restart-now = Bu makineyi şimdi yeniden başlatabilirsiniz.
cli-pause-project-paused = Projenin ajanları duraklatıldı. Diğer projelerdekiler dahil bu makinedeki tüm duraklatılmış ajanların sürdürülmesini istemek için agora agent resume --paused çalıştırın.
cli-pause-some-run = Henüz tüm ajanlar duraklatılmadı. Bu makineyi yeniden başlatmadan önce "agora agent list" çıktısına bakın.
cli-pause-cancelled = Duraklatma iptal edildi. Hiçbir ajan durdurulmadı.
cli-pause-unanswered = Kimse yanıt vermedi, bu yüzden duraklatma iptal edildi. Hiçbir ajan durdurulmadı.
cli-pause-bad-minutes = `--minutes` 1 ile { $max } arasında bir tam sayı olmalıdır.
cli-pause-bad-after-restart = `--after-restart` yalnızca `go-on` veya `wait` olabilir.
cli-pause-coming-back = Duraklatılmış { $count } ajanın sürdürülmesi istendi. Hangilerinin yeniden başladığını agora agent list ile kontrol edin.
cli-agent-standby-usage = Kullanım: agora agent standby AJAN_KİMLİĞİ on|off [--data KLASÖR] ya da agora agent standby show [--data KLASÖR]
cli-agent-standby-on = { $agent_id } durana kadar diğer ajanlardan gelen mesajlar için beklemede ("agora agent standby { $agent_id } off" bunu bitirir).
cli-agent-standby-off = { $agent_id } için bekleme kapalı. Beklemeyi yeniden açana veya ajan yeni bir çalıştırmaya başlayana kadar mesajlar tur başlatmaz.
cli-agent-standby-refused-policy = { $agent_id } beklemeye alınmadı: bu makinenin politikası beklemeyi kapatıyor (mesh.standby).
cli-agent-standby-refused-not_running = { $agent_id } bu makinede çalışmıyor.
cli-agent-standby-refused-unsupported = { $agent_id }, Agora'nın notunu yazamadığı bir terminalde çalışıyor, bu yüzden Agora onun için bir tur başlatamaz. Mesajları kendisi beklerken ulaşılabilir kalır.
cli-agent-standby-refused-stale = { $agent_id } için istek, ajanın şu anki çalışmasından eski olduğu için kullanılmadı. Komutu yeniden çalıştırın.
cli-agent-standby-refused-unreadable = { $agent_id } için istek okunamadı. Komutu yeniden çalıştırın.
cli-agent-standby-no-answer = { $agent_id } için 5 saniye içinde doğrulama alınamadı. Yeniden denemeden önce agora status ve agora agent standby show ile durumu kontrol edin.
cli-agent-standby-unwritable = İstek { $dir } içine yazılamadı.
cli-agent-standby-none = Beklemede olan ajan yok.
cli-agent-standby-reach-waiting = { $agent_id }: şu anda diğer ajanlardan gelen mesajları bekliyor.
cli-agent-standby-reach-wake = { $agent_id }: beklemede. Doğrudan gönderilen bir mesaj bir tur başlatabilir.
cli-agent-standby-reach-unread = { $agent_id }: ne bekliyor ne de beklemede; ona gönderilen mesajlar onları okuyana kadar bekler.
cli-agent-prompted = İstem { $agent_id } ajanına gönderildi
cli-agent-prompt-waiting = { $agent_id } ajanı hâlâ başlıyor; ilk istemi hazır olduğunda gönderilecek (en çok 2 dakika).
cli-agent-prompt-not-sent = { $agent_id } ajanı başladı ancak ilk istemin teslim edilip edilmediği doğrulanamadı. Giriş kutusunu ve son mesajları kontrol edin. Yalnızca istem yoksa ve kutu boşsa şunu çalıştırın: agora agent prompt { $agent_id } METİN
cli-agent-prompt-blocked-hint = Önce ajana yanıt verin ya da metni yine de yazmak için --force ekleyin.
cli-agent-wait-bad-state = --until virgülle ayrılmış durumlar alır: working, blocked, idle, done, exited.
cli-agent-wait-blocked = { $agent_id } ajanı sizi bekliyor: bir yanıt bekliyor.
cli-agent-wait-exited = { $agent_id } ajanı artık çalışmıyor (son durumu: { $state }).
cli-agent-wait-timeout = { $agent_id } ajanı { $seconds } sn beklendi, bekleme bırakıldı; durumu: { $state }.
cli-event-present = { $agent_id } ({ $kind }): { $state }
cli-event-added = { $agent_id } ({ $kind }) göründü: { $state }
cli-event-state = { $agent_id }: { $previous } → { $state }
cli-event-exited = { $agent_id } durdu (son durumu: { $state })
cli-event-running = { $agent_id } yeniden çalışıyor: { $state }
cli-event-restarted = { $agent_id } yeniden başlatıldı (şimdiye dek { $restarts } kez)
cli-event-interrupted = { $agent_id } yarıda kaldı (son durumu: { $state })
cli-event-removed = { $agent_id } artık listede yok
cli-agent-resumed = { $agent_id } ajanı { $worktree } klasöründe devam ettirildi
cli-agent-started-again = { $agent_id } ajanı { $worktree } klasöründe yeniden başlatıldı (yeni bir konuşma)
cli-agent-restart-confines-more = { $agent } başlatıldığı gibi çalışıyor ({ $now }); bu makine artık onu daha sıkı sınırlıyor ({ $next }). Uygulamak için yeniden başlatın.
cli-agent-confinement-unknown = { $agent }, bu makine nasıl sınırlandığını kaydetmeden önce başlatıldı; yeni bir başlatma onu { $next } düzeyinde sınırlar.
doctor-agent-list-aside = Önceki ajan listelerinden biri okunamadı. Kopyası { $detail } konumunda. Yerel hizmet, listedeki kayıtlarla eşleştiremediği ajanları durdurdu. Bu ajanlara buradan devam edemezsiniz. Uyarıyı kaldırmak için kopyayı güvenli bir yere taşıyın.
cli-agent-list-empty = Bu makinede ajan yok.
cli-agent-kinds-empty = Bu makinede ajan tanımı yok.
cli-terminal-detached = { $agent_id } ajanından ayrıldınız.
cli-attach-needs-terminal = Bağlanmak için etkileşimli bir terminal gerekir.
cli-node-not-running = { $socket } adresinde dinleyen bir yerel hizmet yok. "agora" ile başlatın.
cli-node-starting = Yerel hizmet henüz yanıt vermedi. Birkaç saniye beklenecek…
cli-node-not-answering = Yerel hizmet çalışıyor ama { $socket } adresinde yanıt vermiyor. Yeni başlıyor ya da duruyor olabilir; birazdan yeniden deneyin. Bu durum sürerse nedenini görmek için "agora doctor" çalıştırın. İkinci bir yerel hizmet başlatmayın.
cli-node-closed = Yerel hizmet yanıt vermeden bağlantıyı kapattı; bu yüzden isteğin yerine getirilip getirilmediği bilinmiyor. Hizmet duruyor ya da çok fazla dosya açmış olabilir. Birazdan yeniden bakın; bu durum sürerse "agora doctor" çalıştırın.
cli-node-refused = { $socket } adresindeki yerel hizmet bu süreci reddetti. Yerel hizmet yalnızca kendi kullanıcısını kabul eder, sınırlandırılmış bir ajanı asla; komutu yerel hizmeti başlatan kullanıcıyla çalıştırın.
cli-node-shutdown-hold = Kapanmadan önce ajanların durumu kaydediliyor
cli-node-needs-token = Yerel hizmet, yalnızca onu başlatan kullanıcının okuyabildiği denetim belirtecini istiyor ve bu işlem bir belirteç sunamadı. Kısıtlanmış bir ajan yerel hizmetin denetim soketini kullanamaz.
cli-unknown-project = Bu makinede { $project } adlı kayıtlı proje yok.
cli-ambiguous-project = Birden fazla proje kayıtlı; --project ile birini seçin.
cli-plugin-usage = Kullanım: agora plugin new KİMLİK [KLASÖR] | check KLASÖR|DOSYA | pack KLASÖR [--out DOSYA] [--write-hashes] [--watch]
cli-plugin-new-done = { $id } eklentisi { $folder } içinde oluşturuldu. Bu klasörde bir terminal açın. Paketi bir üst klasöre yazmak için `agora plugin pack . --out ../{ $id }.json --write-hashes --watch` çalıştırın. İzlemeyi durdurmak için Ctrl+C tuşlarına basın. Pencerede Eklentiler, Dosyadan yükle… yoluyla { $id }.json dosyasını seçin. Ayrıntılar eklenti klasöründeki README.md dosyasında.
cli-plugin-new-bad-id = "{ $id }" bir eklenti kimliği olamaz: küçük harf, rakam ve "-" kullanın (en fazla 40, "-" ile başlamadan).
cli-plugin-new-exists = { $folder } zaten var; hiçbir şey yazılmadı. Başka bir klasör seçin.
cli-plugin-write-failed = { $path } yazılamadı ({ $reason }). Üst klasörün var olduğunu ve oraya yazabildiğinizi kontrol edin. Dosya salt okunur durumdaysa çıktı için yeni bir dosya adı seçin.
cli-write-denied = { $path } yoluna yazma izniniz yok. Yazabildiğiniz bir klasör seçin.
cli-plugin-ok = { $path } pencerenin denetimlerinden geçiyor: { $name } { $version } ({ $id }), { $panels } panel, görmek istedikleri: { $capabilities }.
cli-plugin-sees-nothing = hiçbir şey
cli-plugin-refused = { $path } reddedilirdi ({ $code }): { $reason }
cli-plugin-error-too-large = 2 MiB'tan büyük; bir eklenti en fazla bu kadar olabilir.
cli-plugin-error-format = bir eklenti paketi değil.
cli-plugin-error-newer-format = paket Agora'nın daha yeni bir sürümü için hazırlanmış.
cli-plugin-error-too-many = bir eklentinin içerebileceğinden fazla dosya var (eklenti tanımı dışında 64).
cli-plugin-error-path = bir dosyanın adında klasör, yol ya da baştaki nokta var ({ $detail }).
cli-plugin-error-link = paket bir bağlantı ya da dosya baytı olmayan başka bir şey içeriyor ({ $detail }).
cli-plugin-error-type = bir dosya eklentinin kullanamayacağı türde ({ $detail }); yalnızca betik, stil sayfası, görsel, yazı tipi, JSON ve metin.
cli-plugin-error-manifest = eklenti tanımı (agora-plugin.json) eksik ya da "{ $detail }" alanı hatalı.
cli-plugin-error-capability = eklenti tanımı pencerenin tanımadığı bir yetki istiyor ({ $detail }).
cli-plugin-error-unlisted = bir dosya eklenti tanımında listelenmemiş ({ $detail }).
cli-plugin-error-missing = eklenti tanımında listelenen bir dosya bulunamadı ({ $detail }).
cli-plugin-error-hash = bir dosya eklenti tanımında belirtilen dosyayla eşleşmiyor ({ $detail }); karmasını yazmak için --write-hashes ile paketleyin.
cli-plugin-error-newer = eklenti Agora { $detail } ya da daha yenisini istiyor; bu sürüm { $version }.
cli-plugin-error-not-a-file = klasörde düz dosya olmayan bir şey var ({ $detail }): eklenti klasörleri düzdür ve bağlantılar izlenmez.
cli-plugin-error-unreadable = okunamadı ({ $detail }).
cli-plugin-watch-needs-out = --watch için --out DOSYA gerekir.
cli-plugin-out-inside = Paket { $folder } klasörünün kendi içine yazılırdı ({ $out }); klasörün yanına yazın.
cli-plugin-hashes-written = Dosyaların karmaları { $folder }/agora-plugin.json içine yazıldı.
cli-plugin-packed = { $folder }, { $out } içine paketlendi ({ $bytes } bayt).
cli-plugin-watching = { $folder } her değişiklikte yeniden paketleniyor. Durdurmak için Ctrl+C.
cli-usage-node-earlier = `agora node …`, `agora wing …` komutunun önceki adıdır; ikisi de her zaman çalışır.
cli-usage-all = Tüm komutlar: agora --help
cli-unknown-command = Bilinmeyen komut “{ $word }”.
cli-did-you-mean = `agora { $name }` demek istediniz mi?
cli-bad-arguments = Komut satırı argümanları anlaşılamadı.
cli-timeout-seconds = `--timeout` için süreyi tam saniye olarak girin. Örneğin iki dakika için `--timeout 120` kullanın.
cli-prompt-timeout-needs-wait = Yanıtı 120 saniye beklemek için `--wait --timeout 120` kullanın. Beklemeyecekseniz `--timeout` seçeneğini kaldırın.
cli-older-than-age = `--older-than` için süreyi gün, saat veya dakika olarak girin. Örneğin `--older-than 7d`, `12h` veya `30m` kullanın.
cli-mcp-launch-refused = Paylaşılan MCP sunucusu { $item } başlatılmadı: { $reason }.
cli-mcp-launch-spent = Bu ajanın paylaşılan MCP sunucusu { $item } için başlatması bu makinece artık bilinmiyor (ajanın çalışması bitti ya da makine o zamandan beri yeniden başladı). Yeniden başlatmak için ajanı yeniden başlatın.
cli-manual-heading = Kılavuzun konuları bunlar. "agora manual KONU" birini yazdırır; "agora manual --json" konuları JSON olarak listeler.
cli-manual-unknown = Kılavuzda "{ $topic }" adlı bir konu yok. Konuları: { $topics }.
cli-manual-topic-scripting = Ajanları kabuktan başlatın, istem gönderin, bekleyin ve durdurun; çıkış kodları ve olaylar.
cli-manual-topic-commands = Tüm komutlar, ne yaptıkları ve çalışan Agora'nızı değiştirip değiştirmedikleri.
cli-manual-topic-themes = Web penceresi ve terminal istemcisi için bir tema dosyası yazın.
cli-manual-topic-layouts = Bir yerleşim dosyası yazın: bölünmeler, sekme grupları ve bölmeler.
cli-manual-topic-keys = Web penceresi ve terminal istemcisi için bir tuş dosyası yazın.
cli-manual-topic-plugins = Bir eklenti yazın: web penceresinde kendi korumalı bölmesinde çalışan bir panel.
cli-manual-topic-mesh = Ajanlar birlikte çalışmak, görev oluşturmak ve görevleri geri bırakmak için bu araçları kullanır.
cli-manual-topic-board = Görev listesini kullanın, bir ajana görev verin ve çalışmasını inceleyin.
cli-manual-topic-files = Agora klasöründe her dosyanın yeri ve nasıl okunduğu.
cli-manual-topic-github = Bir depo bağlayın, pull request ve issue’ları takip edin.
# t-2158: needs a native read.
cli-manual-topic-team = Bir projenin ajanlarına Agora'yı çalıştıran makineden rol ver (lider, geliştirici, gözden geçiren ...).
# ADR-0155 slice 1 (t-2158): `agora team` on the hub's machine. Needs a native read.
cli-team-no-hub = { $dir } klasöründen çalışan bir Agora yok. `agora team` Agora'nızın tuttuğu ekibi okur ve değiştirir; bu yüzden onu Agora'yı çalıştıran makinede çalıştırın.
cli-team-hub-unreachable = Agora yanıt vermedi ({ $reason }). Hiçbir şey değiştirilmedi.
cli-team-not-supported = Bu Agora henüz proje ekiplerini tutmuyor. Hiçbir şey değiştirilmedi.
cli-team-empty = Bu projede henüz kimseye rol verilmemiş. Lider seçmek için `agora team lead PROJE_KIMLIGI MAKINE/AJAN_KIMLIGI` kullanın.
cli-team-bad-role = { $role } adında bir rol yok. Roller: leader, developer, reviewer, communications, board_keeper, none.
cli-team-not-eligible = { $agent }, { $project } projesinde bu değişikliği alamaz: Agora bu adla, ilk çalışmasını doğrulayabildiği bir ajan bilmiyor ya da ayrılacak bir rolü yok. Hiçbir şey değiştirilmedi.
cli-team-lead-done = { $agent } artık { $project } projesinin lideri (ekip sürümü { $version }).
cli-team-role-done = { $agent } artık { $project } projesinde { $role } (ekip sürümü { $version }).
cli-team-role-cleared = { $agent } artık { $project } projesinde rolsüz (ekip sürümü { $version }).
cli-team-unbind-done = { $agent }, { $project } projesindeki rolünü arkasında çalışan bir ajan olmadan koruyor (ekip sürümü { $version }).
cli-team-refused-changed = { $project } projesinin ekibini önce başka biri değiştirdi. `agora team show { $project }` ile yeniden okuyup yeniden seçin. Hiçbir şey değiştirilmedi.
cli-team-refused-run = { $agent } ajanının çalışması bu arada değişti ya da onu başka bir rol tutuyor. Ekibi `agora team show { $project }` ile yeniden okuyup yeniden seçin. Hiçbir şey değiştirilmedi.
cli-team-refused-agent = Agora { $agent } ajanının hangisi olduğunu kanıtlayamıyor ya da ajan { $project } projesinde çalışmıyor. Hiçbir şey değiştirilmedi.
cli-team-refused-unchanged = Bu hiçbir şeyi değiştirmez: { $project } projesinin ekibi zaten böyle.
cli-team-refused-moving = { $project } projesinin görevleri ortak görev listesine taşınıyor. Biraz sonra yeniden deneyin. Hiçbir şey değiştirilmedi.
cli-team-refused-project = O makine artık { $project } projesinin ekibini tutmuyor ya da görevler ortak görev listesine taşındı. `agora team show { $project }` ile yeniden kontrol edip seçiminizi yapın. Hiçbir şey değiştirilmedi.
cli-error = Hata { $code }: { $message }
cli-agent-list-hint = Ajan kimliklerini görmek için `agora agent list` çalıştırın.
cli-launch-setting-hint = Bu ajan türünün ayarlarını kontrol edin. Her `--setting KİMLİK=DEĞER` ayarını yalnızca bir kez belirtin ve desteklenmeyen ayarları kaldırın.
cli-project-cwd-hint = Proje adını kontrol edin veya `--project` yerine `--cwd YOL` kullanın.
cli-cwd-unavailable = “{ $path }” çalışma klasörü olarak kullanılamıyor. `--cwd` ile bu makinede var olan ve erişebildiğiniz bir klasör belirtin.
cli-invalid-directory-identity_changed = Bu klasörün proje kimliği, burada son kez ajan başlatıldığından beri değişti. Yine de başlatmak için --accept-project-id-change ekleyin.
cli-invalid-directory-now-checkout = Bu klasör artık bir Git deposu. Burada son kez ajan başlatıldığında Agora düz bir klasör görmüştü. Git projesinin parçası olarak başlatmak için --accept-project-id-change ekleyin.
cli-worktree-git-missing = Bu makinede Git bulunamadı veya çalıştırılamadı. Kurulum adımlarını görmek için o makinede `agora doctor` çalıştırın ve `git --version` ile kontrol edin.
cli-worktree-no-checkout = Bu klasörde kullanılabilir bir Git deposu bulunamadı. Size ait bir depo seçin. Yeni bir proje için `git init` çalıştırıp ilk commit’i oluşturun.
cli-worktree-no-commit = Bu Git deposunda henüz commit yok. Hazırladığınız dosyaları gözden geçirip `git commit` çalıştırın.

doctor-status-ok = tamam
doctor-status-warn = not
doctor-status-fail = SORUN
doctor-line = [{ $status }] { $text }
doctor-version = Agora { $detail }
doctor-pty = Bu sistemde terminaller destekleniyor.
doctor-pty-unsupported = Terminaller { $detail } üzerinde henüz desteklenmiyor.
doctor-local-sockets = Yerel denetim soketleri destekleniyor.
doctor-local-sockets-unsupported = Yerel denetim soketleri { $detail } üzerinde desteklenmiyor; komut satırı burada bir yerel hizmete ulaşamaz.
doctor-sandbox = Bu makinede ajanlar çalışma alanına kısıtlanabilir (yerel hizmetin ilkesi: { $detail }).
doctor-sandbox-line = Yerel hizmetin ilkesi bazı ajanların kısıtlamasını yükseltiyor: { $detail }.
doctor-sandbox-unsupported = Bu makinede ajanlar kısıtlanamaz (yerel hizmetin ilkesi: { $detail }). "off" dışındaki bir değer, ajanların burada başlamayacağı anlamına gelir.
doctor-offline-full = Klasörüyle sınırlı ve ağı kapalı ajanlar burada başka bir makineye ulaşamaz: yalnızca bu makineye (localhost) ve kendilerine verilen unix soketlerine ulaşır.
doctor-offline-tcp = Klasörüyle sınırlı ve ağı kapalı ajanlar burada hiçbir TCP bağlantısı kuramaz; bu makine (localhost) de buna dahil, bu yüzden yerel bir modele unix soketi üzerinden ulaşılmalıdır. Başka bir ağ soketi de açamazlar (UDP, ping, raw), bu yüzden kendi DNS sorguları reddedilir; 32 bitlik bir program da çalışamaz. Açık kalanlar: unix soketleri, yani buldukları yerel bir ad çözümleme hizmeti (systemd-resolved, avahi), bir docker soketi ya da bir SSH ajanı ağa yine ulaşabilir; ve port seçmeden dinleyen bir TCP soketi, başkalarının bağlanabileceği bir port alır.
doctor-offline-unsupported = Klasörüyle sınırlı ve ağı kapalı ajanlar bu makinede başlatılamaz ({ $detail }): makine onları ağdan uzak tutamaz. Linux'ta bunun için çekirdek 6.7 veya daha yenisi (Landlock ağ kuralları), seccomp filtreleri ve x86_64 ya da aarch64 bir işlemci gerekir.
doctor-git = Git kullanılabilir ({ $detail }).
doctor-git-missing = Git bulunamadı veya çalıştırılamadı. Git’i sisteminizin paket yöneticisiyle kurup `git --version` ile kontrol edin. Agora, her ajana ayrı bir çalışma alanı vermek için Git’e ihtiyaç duyar.
doctor-git-missing-windows = Git bulunamadı veya çalıştırılamadı. Gerekirse Git for Windows kurun. Yeni bir terminal açıp `git --version` çalıştırın. Agora, her ajana ayrı bir çalışma alanı vermek için Git’e ihtiyaç duyar.
doctor-git-missing-macos = Git bulunamadı veya çalıştırılamadı. Kurmak için `xcode-select --install` çalıştırın, ardından `git --version` ile kontrol edin. Agora, her ajana ayrı bir çalışma alanı vermek için Git’e ihtiyaç duyar.
doctor-login-start = Bu makinede oturum açtığınızda Agora kendiliğinden başlıyor.
doctor-login-start-none = Bu makinede Agora'nın kendi oturum açma hizmeti kurulu değil (`agora service install` kurar).
doctor-login-start-program = "{ $detail }" oturum açma hizmeti bundan başka bir programı başlatıyor: { $program }.
doctor-login-start-partly = Agora'nın bu makinedeki oturum açma hizmetleri tam değil: biri eksik, kapalı veya başka bir Agora klasörünü başlatıyor. `agora service status` hangisi olduğunu söyler.
doctor-desktop-app = Agora uygulaması kurulu ({ $detail }); `agora desktop` onu açar.
doctor-desktop-app-none = Agora uygulaması kurulu değil; `agora web` Agora'yı tarayıcıda açar. Uygulamanın kurulum dosyaları { $detail } adresinde.
doctor-desktop-app-missing = Bu makine Agora uygulamasını açıyor (ui = "desktop"), ama uygulama kurulu değil, bu yüzden tarayıcı açılıyor. { $detail } adresinden alın.
doctor-github-key-readable = { $detail } konumundaki GitHub App anahtarının dosya izinleri, gruba veya diğer kullanıcılara okuma izni veriyor. İzinleri 0600 olarak ayarlayın.
doctor-github-gh-read-off = Bir projenin GitHub’ını bu makinenin kendi gh oturumuyla okumak kapalı (ilke dosyasında github.gh_read = off).
doctor-github-config-unreadable = GitHub bağlantıları dosyası { $detail } var ama okunamıyor; bu yüzden içindeki hiçbir bağlantı çalışmıyor. Agora'yı çalıştıran kullanıcının okuyabileceği normal bir dosya olmalı.
doctor-github-config-invalid = GitHub bağlantıları dosyasında ({ $detail }) bir hata var; bu yüzden içindeki hiçbir bağlantı çalışmıyor. Hatayı düzeltin ya da dosyayı başka yere taşıyıp yeniden bağlayın.
doctor-folder-open = Veri klasörü { $detail } bu makinenin diğer kullanıcılarına kapalı değil. Yerel hizmet bir sonraki başlayışında onu kapatır.
doctor-ledger-unreadable = Bu makinedeki ajanların kaydı { $detail } bozuk. Yerel hizmet bir sonraki başlayışında onu adında "unreadable" geçen bir dosya olarak kenara alır ve ikinci kopyadan sürdürür; kopya yoksa yeni bir kayıt açar.
doctor-link-ca-invalid = Agora'nızın saklanan sertifikası { $detail } bozuk; bu yüzden bu makine ona bağlanamaz. Bu makineyi agora join ile yeniden bağlayın.
doctor-github-gh-binding = { $detail } projesi, { $repository_id } numaralı GitHub deposuna bu makinenin gh oturumuyla salt okunur olarak erişiyor.
doctor-github-gh-binding-off = { $detail } projesi gh üzerinden { $repository_id } numaralı GitHub deposuna bağlı, ama ilke dosyası bunu kapatıyor (github.gh_read = off); okunmuyor.
doctor-github-gh-binding-no-gh = { $detail } projesi gh üzerinden { $repository_id } numaralı GitHub deposuna bağlı, ama yerel hizmet başlarken PATH üzerinde gh bulunamadı. GitHub CLI’ı kurun ve yerel hizmeti yeniden başlatın.
doctor-git-identity-missing = Buradaki ajanların git kimliği yok, bu yüzden commit yapamazlar. "git config --global" ile "user.name" ve "user.email" değerlerini ayarlayın.
doctor-control-token-reachable = Buradaki ajanlar yerel hizmetin denetim belirtecini ({ $detail }) okuyabilir, çünkü yerel hizmetin klasörü ajanların okuyabildiği veya yazabildiği bir klasörün içinde (örneğin /tmp altında). Ajanlar başlamayacak. Yerel hizmetin klasörünü (--data) ilkedeki klasörlerin dışına taşıyın.
doctor-protected-path-reachable = Buradaki ajanlar bu yerel hizmetin kendi dosyalarını ({ $detail }) okuyabilir, çünkü bunlar ajanların okuyabildiği veya yazabildiği bir klasörün içinde (/tmp, /var, /opt, /etc ya da /run altında veya ilkedeki bir klasörde) ve bu sistem onları orada kapalı tutamıyor. Ajanlar başlamayacak. Yerel hizmetin veri klasörünü (--data) ya da ajan türleri klasörünü (--manifests) bu klasörlerin dışına, örneğin ev klasörünüzün altına taşıyın.
doctor-sockets-profile = Bu makinedeki korumalı alan profili, ajanlara verilmemiş unix soketlerini (ssh-agent, oturum veri yolu, docker, tmux) reddedecek şekilde ayarlıdır. Bir macOS geliştiricisi bunu 17.11.2026'da gerçek bir Mac'te ölçtü: ajanın kendi soketi çalışır, başka bir soket reddedilir ve ad çözücü çalışır. Diğer sistem soketleri (her araçta DNS, https üzerinden git, cargo, npm, Claude Code, Codex) gerçek ajanlarla henüz ölçülmedi; listede adı geçmeyen bir sokete ihtiyaç duyan araç çalışmayabilir, onu `sandbox.sockets` ile ekleyin.
doctor-sockets-kernel = Bu makinede korumalı çalışan ajanlar yalnızca kendilerine verilen unix soketlerine (kendi soketleri, çalışma ağaçlarındakiler ve `sandbox.sockets` ile verilenler) ve kendi açtıklarına ulaşır: çekirdek geri kalanı, örneğin ssh-agent, oturum veri yolu, docker ve tmux soketlerini reddeder. `sandbox.sockets` içindeki bir hizmet yeniden başlarsa, çalışan bir ajan yeniden başlatılana kadar o sokete ulaşamaz.
doctor-sockets-token = Bu makinede korumalı çalışan ajanlar yalnızca kendilerine verilen kanallara ve unix soketlerine ulaşır (kendi kanalları, çalışma ağaçlarındaki soketler ve `sandbox.sockets` ile verilenler): korumanın kısıtlı belirteci geri kalanı, örneğin sizin adlandırılmış kanallarınızı, Docker'ın kanalını ve bir ssh-agent'ı reddeder. 01.12.2026'da bir Windows makinesinde ölçüldü. Kısıtlanmayanlar: başka bir programın bu makinenin tüm kullanıcılarına açtığı bir kanal veya soket ve bu makineye TCP (localhost).
doctor-confined-powershell = Bu makinede korumalı çalışan bir ajan Windows PowerShell 5.1'i başlatamaz: PowerShell kullanıcı kayıt defterinizi (HKCU) okur ve korumalı bir ajana bu izin verilmez. Korumalı bir Kabuk bunun yerine { $detail } çalıştırır. 03.12.2026'da bir Windows makinesinde ölçüldü; PowerShell 7 (pwsh) ölçülmedi.
doctor-confined-folder-unlabelable = Kısıtlı bir ajan { $detail } içinde başlayamaz: orada etiketini değiştiremezsiniz (D: gibi bir veri sürücüsünün varsayılan izinleri bunu vermez) ve Agora bu hakkı kendine hiçbir zaman vermez. Bir kez `agora confinement prepare-folder "{ $detail }"` çalıştırın: klasörün izinlerini yalnızca size, SYSTEM ve Administrators'a bırakır; `--undo` onları geri getirir.
doctor-confined-shared-shm = Bu makinedeki kısıtlı ajanlar /dev/shm'yi (POSIX paylaşımlı bellek) paylaşıyor; Chromium ve Python'un multiprocessing modülü buna ihtiyaç duyar. Bir kısıtlı ajan, başka birinin oradaki paylaşımlı bellek nesnelerini okuyabilir ya da değiştirebilir. Birbirini görmemesi gereken ajanları farklı kullanıcılar olarak çalıştırın.
doctor-private-temp-missing = Bu makinedeki kısıtlı ajanların kendilerine ait geçici klasörü yok. Agora'nın kullandığı klasör ({ $detail }) buna uygun değil: ya hepsinin kullanabildiği /tmp içine çıkıyor ya da yolu izlenemiyor; sistem başka bir klasör de göstermedi. Bir kısıtlı ajan, başka birinin geçici dosyalarını okuyabilir ya da değiştirebilir. Agora'yı, TMPDIR değeri /tmp dışında ve yalnızca sizin açabildiğiniz bir klasörün tam yolu olacak şekilde başlatın.
doctor-confined-namespaces = Burada her kısıtlı ajan kendine ait bir /dev/shm alıyor; terminal açabiliyorsa kendine ait bir terminal alanı da.
doctor-confined-held = Kısıtlı ajanlar burada bu makinenin ajan koruyucusu üzerinden başlar; yerel hizmet yeniden başlasa ya da güncellense de çalışmayı sürdürürler. Varsayılan budur; bu makinenin politikasındaki sandbox.hold = off satırı bunu kapatır.
doctor-confined-not-held = Kısıtlı ajanlar burada yerel hizmetin içinde başlar ve hizmet yeniden başlayınca ya da güncellenince sona erer, çünkü bu makinenin politikası onların korunmasını kapatıyor (sandbox.hold satırı). Çalışmayı sürdürmeleri için o satırı silin, sonra yerel hizmeti yeniden başlatın.
doctor-confined-held-old-keeper = Şu an çalışan ajan koruyucusu ({ $pid } numaralı süreç) bağlantı protokolünün { $detail }. sürümünü kullanıyor; bu, kısıtlı ajanları başlatmak için çok eski: o değiştirilene kadar kısıtlı ajanlar yerel hizmetin içinde başlar ve hizmet yeniden başlayınca ya da güncellenince sona erer. Ajanlarını durdurabileceğiniz bir zamanda "agora down --agents", sonra "agora" komutunu çalıştırın.
doctor-confined-held-no-step-keeper = Şu an çalışan ajan koruyucusu ({ $pid } numaralı süreç), kısıtlı ajanların içinde başlatılabildiği sürümden öncesine ait: her kısıtlı başlatmaya "burada değil" yanıtı verir; bu yüzden kısıtlı ajanlar yerel hizmetin içinde başlar ve hizmet yeniden başlayınca ya da güncellenince sona erer. Ajanlarını durdurabileceğiniz bir zamanda "agora down --agents", sonra "agora" komutunu çalıştırın.
doctor-hook-grant-kept = { $reason ->
    [holder-running] Kısıtlı bir ajanın hooks dosyası, { $pid } numaralı süreç çalıştığı sürece ona açık ({ $detail }); o çalışma bitince yerel hizmet izni geri alır.
    [awaiting-sweep] Kısıtlı bir ajanın hooks dosyası hâlâ ona açık ({ $detail }), ama onu çalıştıran süreç ({ $pid }) sona erdi. Yerel hizmet bir sonraki başlayışında izni geri alır.
    [objects-changed] Kısıtlı bir ajanın hooks dosyası izni ({ $detail }) olduğu gibi bırakıldı: çalışması bitti, ama dosya ya da klasörü o zamandan beri değiştirildi; bu yüzden yerel hizmet orada hiçbir şeyi değiştirmiyor. Yeni bir başlatma onu kullanmaz.
    [version-1] Kısıtlı bir ajanın, yerel hizmetin daha eski bir sürümünden kalan hooks dosyası izni ({ $detail }) olduğu gibi bırakıldı: o sürüm çalışmayı hangi sürecin tuttuğunu kaydetmedi; yerel hizmet çalışmanın bittiğini kanıtlayamadığı için hiçbir şeyi değiştirmiyor. Yeni bir başlatma onu kullanmaz.
   *[other] Kısıtlı bir ajanın hooks dosyası izninin kaydı ({ $detail }) okunamıyor; bu yüzden yerel hizmet onun için hiçbir şeyi değiştirmiyor. Yeni bir başlatma onu kullanmaz.
}
doctor-program-read-kept = Bu makinedeki her kısıtlı ajan { $detail } klasörünü okuyabilir: kısıtlı ajanlarının çalıştırdığı bir programın klasörü; kısıtlı bir başlatma her seferinde içindeki her dosyadan geçmesin diye açık tutuluyor. `agora confinement forget-programs` onu yeniden kapatır.
doctor-program-read-kept-incomplete = { $detail } klasörünü kısıtlı ajanlara açmaya başlandı ve bitirilmedi, bu yüzden bir kısmı açık, bir kısmı kapalı olabilir. Bu programı çalıştıran bir sonraki kısıtlı başlatma işi bitirir; `agora confinement forget-programs` onu yeniden kapatır.
doctor-program-reads-unreadable = Kısıtlı ajanlara açık tutulan program klasörlerinin listesi ({ $detail }) okunamıyor, bu yüzden her başlatmada yeniden açılıyorlar.
# K19: needs a native read.
doctor-shutdown-notice-missing = Bu makine kapanırken ya da yeniden başlarken yerel hizmete haber vermiyor (sistem veriyolunda logind yok; bir konteynerde ya da systemd'siz bir sistemde olduğu gibi): yerel hizmet durumunu yalnızca durması istendiğinde kaydeder, bu yüzden o anda yazmakta olduğu şey yarım kalabilir.
doctor-disk-low = { $detail } klasörünü tutan diskte yalnızca { $free } GB boş yer var (diskin %{ $percent } kadarı). Dolu bir diskte yerel hizmet başlayamaz, çalışan da kaydedemediklerini kaybeder. O diskte yer açın.
doctor-disk-full = { $detail } klasörünü tutan disk dolu: Agora oraya hiçbir şey kaydedemiyor. O diskte yer açın. Çalışan ajanlar çalışmaya devam eder.
doctor-temp-low = Geçici dosyaların klasöründe ({ $detail }) yalnızca { $free } MB boş yer var. Ajanlar ve çalıştırdıkları programlar oraya dosya yazar, yer yoksa hata verebilir. Orada biraz yer açın; içindekilerin çoğu başka programların olabilir.
doctor-open-files-low = { $detail ->
        [hub] Agora'nızın programında
        [keeper] Ajan koruyucusunda
       *[other] Yerel hizmette
    } { $limit } dosya sınırının { $open } tanesi açık. Her ajan yaklaşık on dosya kullanır; sınır dolunca yeni ajan başlamaz ve bağlantılar kurulamaz. İhtiyacınız olmayan ajanları durdurun ya da makinenin açık dosya üst sınırını yükseltin.
doctor-open-files-full = { $detail ->
        [hub] Agora'nızın programı
        [keeper] Ajan koruyucusu
       *[other] Yerel hizmet
    } neredeyse hiç yeni dosya açamıyor ({ $limit } sınırının { $open } tanesi açık): yeni ajanlar başlamaz ve bağlantılar kurulamaz. Çalışan ajanlar sürer. İhtiyacınız olmayan ajanları durdurun ya da makinenin açık dosya üst sınırını yükseltin.
doctor-confined-namespaces-off = Kısıtlı ajanlar burada kendilerine ait ad alanı alamıyor ({ $detail ->
    [userns_restricted] Ubuntu, bir programa kullanıcı ad alanını yalnızca buna izin veren bir AppArmor profiliyle veriyor; `sudo agora confinement enable-namespaces` Agora için bir tane yazar
    [userns_disabled] ayrıcalıksız kullanıcı ad alanları kapalı: kernel.unprivileged_userns_clone = 0
    [max_user_namespaces] sistemin kullanıcı ad alanı sınırı 0 ya da doldu
    [mount_refused] sistem ad alanının içinde bir bağlamayı reddetti
   *[other] bu sistem buna izin vermiyor
}); bu yüzden eskisi gibi, /dev/shm'yi paylaşarak başlıyorlar.
doctor-confined-namespaces-profile-writable = Kısıtlı ajanlara kendi ad alanlarını veren AppArmor profili { $detail } programını adlandırıyor ve bu program artık root dışında başkaları tarafından yazılabiliyor: onu yazabilen herkes oraya herhangi bir program koyup kullanıcı ad alanı alabilir. `sudo agora confinement disable-namespaces` çalıştırın, sonra root'a ait bir kopya için yeniden etkinleştirin.
doctor-confined-namespaces-profile-moved = Kısıtlı ajanlara kendi ad alanlarını veren AppArmor profili { $detail } programını adlandırıyor, ama bu program { $program } (bir güncelleme onu taşıdı): `sudo agora confinement enable-namespaces` komutunu yeniden çalıştırın, sonra yerel hizmeti yeniden başlatın.
doctor-confined-namespaces-node-replaced = Yerel hizmet (süreç { $detail }) başladığından beri bir güncellemenin değiştirdiği programı hâlâ çalıştırıyor; kısıtlı ajanlara kendi ad alanlarını veren AppArmor profili onu artık kapsamayabilir: kısıtlı ajanlar başlamayabilir. Yerel hizmeti yeniden başlatın (agora down, sonra agora; ya da oturum açma hizmetini yeniden başlatın).
doctor-sockets-pipes-ignored = Yerel hizmetin politikası `sandbox.sockets` içinde hiçbir korumanın veremeyeceği adlandırılmış kanallar listeliyor (bu, başka bir programın kendi izinlerini değiştirmek olurdu): { $detail }. Kısıtlı ajanlar yine de onlara ulaşamaz.
doctor-sockets-abstract = Agora bu makinede dosya olan unix soketlerini kısıtlamaz: bir ajan hâlâ ssh-agent, oturum veri yolu, docker veya tmux soketine ulaşabilir (yalnızca soyut soketler kapalıdır). Diğer tek katman ortam değişkeni temizliğidir ve soketi arayan bir ajan onu bulabilir. Yani kısıtlama burada hatalara karşı korur, dışarı çıkmak isteyen bir programa karşı değil: program, sizin adınıza çalışan bir hizmetten (örneğin systemd ya da docker) dışarıda bir şey başlatmasını isteyebilir.
doctor-sockets-none = Bu makine ({ $detail }) unix soketlerini kısıtlayamaz: tek katman ortam değişkeni temizliğidir ve ssh-agent, oturum veri yolu, docker veya tmux soketini arayan bir ajan onu bulabilir. Yani kısıtlama burada hatalara karşı korur, dışarı çıkmak isteyen bir programa karşı değil: program, sizin adınıza çalışan bir hizmetten dışarıda bir şey başlatmasını isteyebilir.
doctor-env-scrubbed = Ajanlar bu değişkenleri yerel hizmetten devralmaz: { $detail }. Birini geçirmek için yerel hizmetin politikasında "sandbox.pass_env" satırına yazın.
doctor-env-passed = Yerel hizmetin politikası bu değişkenleri ajanlara geçirir: { $detail }. Her biri bir ajana kullanıcının anahtarlarını veya oturumlarını verebilir.
doctor-data-dir = Veri klasörüne yazılabiliyor: { $detail }
doctor-data-dir-unwritable = Veri klasörüne yazılamıyor: { $detail }
doctor-node = { $detail } adresinde bir yerel hizmet çalışıyor.
doctor-standby-revoked = Agora, bu makinenin kendisinden kaldırıldığını söylüyor; bu makine yine de { $detail } içinde bir yedek kopya tutuyor. Kopya bilerek tutuluyor (Agora ona sildiremez); gitmesi gerekiyorsa klasörü elle kaldırın.
doctor-standby-schema = Agora bu makinenin yedek kopyasına hizmet vermiyor: bu makinedeki Agora başka bir biçimde yazıyor. Bu makinedeki Agora'yı güncelleyin.
doctor-standby-copy-broken = { $detail } içindeki yedek kopya okunamıyor ya da yazılamıyor. Klasörü ve boş alanı kontrol edin.
doctor-node-not-answering = Yerel hizmet çalışıyor ama { $detail } adresinde yanıt vermiyor. Çok fazla açık dosyası olabilir: gerekmeyen pencereleri ve bağlantıları kapatıp yeniden bakın. Bu durum sürerse "agora down", ardından "agora" ile yeniden başlatın; bu sırada kaç ajanın çalışmaya devam edeceğini `agora status` gösterir. İkinci bir yerel hizmet başlatmayın.
doctor-node-not-running = { $detail } adresinde çalışan bir yerel hizmet yok. "agora" ile başlatın.
doctor-manifests = { $detail ->
        [one] 1 ajan tanımı yüklendi.
       *[other] { $detail } ajan tanımı yüklendi.
    }
doctor-agent-installed = { $detail } ({ $from ->
        [built-in] yerleşik
        [registry] herkese açık ajan listesinden, denenmedi
        [update] yerleşik, güncellenmiş ekran kurallarıyla
       *[folder] tanımlar klasöründen
    }): `{ $program }` bulundu{ $by ->
        [agora] , Agora kurdu (sürüm { $version })
        [you] , siz kurmuşsunuz
       *[other] {""}
    }.
doctor-agent-missing = { $detail } ({ $from ->
        [built-in] yerleşik
        [registry] herkese açık ajan listesinden, denenmedi
        [update] yerleşik, güncellenmiş ekran kurallarıyla
       *[folder] tanımlar klasöründen
    }): bu makine `{ $program }` programını PATH içinde bulamıyor. Programı bu makineye kurun ya da yerel hizmeti `{ $program }` komutunun çalıştığı bir terminalden başlatın.
doctor-agent-outside-path = { $detail } ({ $from ->
        [built-in] yerleşik
        [registry] herkese açık ajan listesinden, denenmedi
        [update] yerleşik, güncellenmiş ekran kurallarıyla
       *[folder] tanımlar klasöründen
    }): `{ $program }` programı `{ $folder }` klasöründe; burası Agora'nın PATH'inde değil. { $os ->
        [windows] Windows oturumunu kapatıp tekrar açın veya Agora'yı `{ $program }` programının çalıştığı bir terminalden yeniden başlatın.
       *[other] Agora'yı `{ $program }` programının çalıştığı bir terminalden yeniden başlatın (`agora down`, sonra `agora`). Agora oturum açtığınızda başlıyorsa orada önce `agora service install` komutunu çalıştırın.
    }
doctor-agent-install-dir-refused = { $detail }: kurulum klasörü { $dir } aranmıyor: { $why ->
    [node] Agora'nın kendi klasörlerinden biri, onlardan birini içeriyor ya da onlara gidiyor
   *[secret] gizli bir klasör, gizli bir klasörü içeriyor ya da ona gidiyor
    }.
doctor-agent-broken = { $detail } ({ $from ->
        [built-in] yerleşik
        [registry] herkese açık ajan listesinden, denenmedi
        [update] yerleşik, güncellenmiş ekran kurallarıyla
       *[folder] tanımlar klasöründen
    }): `{ $program }` orada ama bu hesap onu çalıştıramıyor. Dosyayı çalıştırılabilir yapın ya da yeniden kurun.
doctor-policy-path-dropped = Bu makinenin politika dosyasındaki "{ $detail }" satırı yerel hizmetin kullanamayacağı bir yol içeriyor (göreli, ".." ya da ev klasörü olmayan "~"); ajanlar bu yol olmadan başlar. Tam bir yol ya da "~/" ile başlayan bir yol yazın.
doctor-policy-path-missing = Bu makinenin politika dosyasındaki "{ $detail }" satırı henüz var olmayan bir yol içeriyor; yol oluşana kadar ajanlar onsuz başlar.
doctor-policy-write-terminals = Bu makinenin politika dosyasındaki "{ $detail }" satırı sınırlanmış ajanların terminal açmasına izin veriyor ve böylece kullanıcının bütün terminallerini bu makinedeki her sınırlanmış ajana yeniden açıyor: bir ajan başka bir terminalde (başka bir ajanınkinde ya da kendi kabuğunuzda) yazdıklarınızı okuyabilir ve oraya yazabilir. Bunu yalnızca bir ajanın kendi terminallerini açması gerekiyorsa tutun (tmux, script, expect).
doctor-policy-restart = Yerel hizmet, politika dosyası { $detail } ayarlarının çoğunu yalnızca başlarken okur. Bazı ayarlar (örneğin signed_commands ve flow) çalışırken izlenir; her değişikliğin uygulandığından emin olmak için yerel hizmeti yeniden başlatın (agora down, sonra agora; ya da oturum açma hizmetini yeniden başlatın). Bir cihaza güvenmek ya da onu kaldırmak yeniden başlatma gerektirmez.
doctor-policy-changed = Politika dosyası { $detail } yerel hizmet başladıktan sonra değişti. Bazı ayarlar (örneğin signed_commands ve flow) çalışırken izlenir; her değişikliğin uygulandığından emin olmak için yerel hizmeti yeniden başlatın (agora down, sonra agora; ya da oturum açma hizmetini yeniden başlatın).
doctor-signed-commands = Agora'nız üzerinden bu makineye gelen komutlar, güvendiğiniz cihazlardan birinin imzasını ister: { $detail }.
doctor-signed-commands-team = Bazı cihazlar belirli projelerle sınırlı; bu yüzden Agora'nız üzerinden gelen ve bir şeyi değiştiren her komut, güvenilen bir cihazın imzasını ister: { $detail }.
doctor-signed-commands-none = Agora'nız üzerinden bu makineye gelen komutlar (bir ajanı durdurmak, terminaline yazmak, dosya yazmak) cihazınızın imzası olmadan çalışır; yani Agora'yı ele geçiren biri de bunları gönderebilir. Pencereden bir klasörde ajan başlatmak her zaman imzalıdır. İmza istemek için { $detail } dosyasına şu satırı ekleyin: signed_commands = agent.start, agent.stop, agent.prompt, task.dispatch, terminal.input, files.write
doctor-signed-commands-unparseable = { $detail } dosyasındaki bir signed_commands satırı okunamıyor ("=" yok ya da ardından virgülle ayrılmış komut adları gelmiyor); bu yüzden bu makine Agora'nız üzerinden gelen ve bir şeyi değiştiren her komut için (ajan başlatmak ya da durdurmak, terminaline yazmak, dosya yazmak) izin istiyor. Satırı "signed_commands =" ve ardından virgülle ayrılmış, imzalanacak komutlar olarak yazın ya da silin.
doctor-signed-commands-misspelled = Politikadaki "{ $detail }" anahtarı yanlış yazılmış bir signed_commands gibi görünüyor: bu makine onu anlamıyor, bu yüzden hiçbir komut için imza istemiyor. Anahtarı tam olarak signed_commands diye yazın, ardından "=" ve imzalanacak komutları virgülle ayırarak ekleyin.
doctor-typing-asks = Agora'nız üzerinden bu makinenin terminal ajanlarına yazmak her seferinde güvenilen bir cihazın iznini ister ("agora wing typing free" bunu kapatır).
doctor-typing-team-asks = Agora'nız üzerinden bu makinenin terminal ajanlarına yazmak her seferinde sorar ve buradaki bir cihaz belirli projelerle sınırlı oldukça öyle kalır.
doctor-typing-never-asks = Agora'nız üzerinden bu makinenin terminal ajanlarına yazmak hiç sormaz; yani Agora'yı ele geçiren biri de onlara yazabilir, buradaki herhangi bir ajana görev verebilir ve mesaj gönderebilir. Yeniden sorması için: agora wing typing ask
# t-944: needs a native read.
doctor-signed-detail = Bu makinede tek seferlik yanıtınızın imzası, size gösterilen işlemi ve ayrıntılarını da kapsamalı (approvals.signed_detail = required). Bunlar ajanın isteğiyle eşleşmezse makine yanıtı reddeder.
# t-944: needs a native read.
doctor-signed-detail-optional = Bu makine, imzası size gösterilen işlemi ve ayrıntılarını kapsamayan eski yöntemle verilmiş tek seferlik yanıtları da kabul ediyor. Bu imzalarla makine, size gösterilen isteğin ajanın isteğiyle aynı olduğunu denetleyemez. Pencereleriniz ve terminal istemcileriniz güncellenince { $detail } dosyasına "approvals.signed_detail = required" satırını ekleyin ve yerel hizmeti yeniden başlatın.
doctor-devices = { $detail ->
    [one] Bu makinede bir cihaz güvenilir
   *[other] Bu makinede { $detail } cihaz güvenilir
}; bunlardan { $unlimited } tanesi her projede işlem yapabilir.
doctor-devices-none = Bu makinede henüz güvenilen bir cihaz yok, bu yüzden imzalı hiçbir isteği kabul etmez: pencereden gelen onaylar ve başlatmalar burada reddedilir. Tarayıcınıza ya da terminalinize "agora wing trust --from-hub" ile güvenin.
doctor-hub-record-trust-file = Bu makine Agora kaydını reddetti, çünkü { $detail } dosyasını okuyamıyor ve kaydı imzalayan cihazın kaldırılıp kaldırılmadığını bilemiyor. Dosya düzelene kadar Agora başka bir makineye taşınırsa bu makine onu izlemez. Bu makinenin veri klasöründe o dosyadaki bozuk satırı düzeltin ya da çıkarın (diğerlerini koruyun) veya dosyayı bir yedekten geri yükleyin; dosyanın tamamını silmeyin, kaldırdığınız bir cihaz yeniden güvenilir olabilir.
doctor-hub-record-untrusted = Bu makine Agora kaydını reddetti: kaydı { $detail } cihazı imzalamış ve bu makine o cihaza kendi cihazlarınızdan biri olarak güvenmiyor. Bu yüzden Agora başka bir makineye taşınırsa bu makine onu izlemez. Burada "agora wing trust --from-hub" çalıştırın, gösterdiği parmak izini o tarayıcıdaki "Bu cihaz" ile karşılaştırın ve y ile onaylayın.
doctor-skip-permissions = { $detail ->
    [allow] Ajanlar, onayınız ve imzanızla, izin sorularını atlayan bir kipte başlatılabilir (politika: skip_permissions = allow).
    [confined_only] Ajanlar izin sorularını yalnızca sınırlandırılmışken atlayabilir (politika: skip_permissions = confined_only).
   *[other] Hiçbir ajan izin sorularını atlayan bir kipte başlatılamaz (politika: skip_permissions = forbid).
}
# ADR-0147; needs a native read.
doctor-mesh-tell-idle = { $detail ->
    [on] Yardımcı ajanlara (başka bir ajanın başlattıkları) ve kendilerine verilen bir görev üzerinde çalışan ajanlara ilk turlarından sonra, turlar arasında bekleyen mesajlar hatırlatılır. Sizin başlattığınız diğer ajanlara asla (politika: mesh.tell_idle; "mesh.tell_idle = false" bunu kapatır).
    [off] Ajanlar bekleyen mesajları gelen kutularını okuduklarında görür; pencere her ajanın okunmamış sayısını gösterir. Varsayılan budur ("mesh.tell_idle = true" yardımcı ajanlara ve verilen bir görev üzerinde çalışan ajanlara hatırlatır).
   *[other] Bekleyen mesajlar yalnızca şu türlerdeki yardımcı ajanlara ve verilen bir görev üzerinde çalışan ajanlara, ilk turlarından sonra hatırlatılır: { $detail } (politika: mesh.tell_idle).
}
doctor-notice-left-in-box = Eski bir Agora sürümü şu ajanların giriş kutusuna bir bekleyen mesaj bildirimi yazdı ve hiç göndermedi: { $detail }. Agora onu sizin yerinize göndermez ve kutusu boşalana kadar böyle bir ajana yeni bildirim ulaşmaz: ajanın terminalinde Enter'a basın ya da kutuyu temizleyin.
doctor-notice-box-occupied = { $detail } için uyanma bildirimi kısa süre önce giriş kutusunda metin bulunduğu için gönderilmedi. Her ajanın terminalini kontrol edin.
doctor-notice-box-narrow = { $detail } için uyanma bildirimi, terminalleri çok dar olduğu için kısa süre önce gönderilmedi. Her birini en az 40 sütun genişliğe getirin.
doctor-mesh-standby = Bu ajanlar durana kadar diğer ajanlardan gelen mesajlar için beklemede: { $detail } ("agora agent standby AJAN_KİMLİĞİ off" bunu bitirir).
doctor-mesh-standby-none = Beklemede olan ajan yok. "agora agent standby AJAN_KİMLİĞİ on", çalışan bir ajanı durana kadar diğer ajanlardan gelen mesajlara ulaşılabilir tutar (politika: mesh.standby).
doctor-mesh-standby-off = Diğer ajanlardan gelen mesajlar için bekleme bu makinede kapalı (politika: mesh.standby = off).
doctor-mesh-wake-terminal-leader = Proje liderinden doğrudan gelen bir mesaj, bir süre kimse yazmadıktan sonra bu makinedeki boşta bekleyen bir terminal ajanını ilk turundan önce bile uyandırabilir (politika: mesh.wake_terminal = leader). Host modundaki ajanlara terminale yazı yazmak yerine bildirim gönderilir. "agora agent standby AJAN_KİMLİĞİ off" bir ajanı bunun dışında bırakır.
doctor-mesh-wake-terminal-any = İlk turundan sonra herhangi bir ajandan doğrudan gelen bir mesaj, bir süre kimse yazmadıktan sonra bu makinedeki boşta bekleyen bir terminal ajanını uyandırabilir. İlk turdan önce ajanı yalnızca projesinin lideri uyandırabilir (politika: mesh.wake_terminal = any). Host modundaki ajanlara terminale yazı yazmak yerine bildirim gönderilir. "agora agent standby AJAN_KİMLİĞİ off" bir ajanı bunun dışında bırakır.
doctor-mesh-wake-terminal-off = Agora, beklemeye almadığınız sürece bu makinede terminaldeki ajanlara onlara gönderilen mesajlar için bir şey yazmaz (politika: mesh.wake_terminal = off).
doctor-mesh-wake-numbers = Agora, diğer ajanlardan gelen mesajlar için bu makinedeki bir ajanı saatte en fazla { $wakes } kez uyandırır ve bir terminale ancak orada { $seconds } saniyedir kimse yazmadıysa yazar. 20'nin üzerindeki sayı yalnızca ajanın planında yer varken geçerlidir (politika: mesh.wakes_per_hour, mesh.wake_quiet).
doctor-mesh-wake-number-ignored = Bu makinenin politika dosyasındaki "{ $detail }" satırı kullanılamadı. Geçerli uyandırma ayarlarını agora doctor ile kontrol edin. mesh.wake_quiet 30s ile 1h arasını (90s veya 5m gibi), mesh.wakes_per_hour 1 ile 60 arasını alır.
doctor-mesh-peer-mail-on = Tur sürerken mesaj bildirimi alabilen ajanlarda, bildirimler diğer ajanlardan doğrudan gelen mesajları da hesaba katabilir (mesh.peer_mail = on). Bu ayar kendi başına tur başlatmaz veya sürmekte olan turu uzatmaz.
doctor-mesh-peer-mail-off = Tur sürerken mesaj bildirimi alabilen ve beklemede olmayan ajanlarda, diğer ajanlardan doğrudan gelen mesajlar liderin bildirimlerinde hesaba katılmaz (mesh.peer_mail = off). Bu mesajlar gelen kutusunda kalır.
doctor-message-tools-allowed = Bu makinedeki Claude Code ajanları, sonraki başlatılışlarından itibaren ajanlarınız arasındaki mesajları sormadan okur ve gönderir (politika: mesh.unasked_tools = messages). Yeniden sorulması için: `agora wing message-tools ask`.
doctor-message-tools-ask = Bu makinedeki Claude Code ajanları, ajanlarınız arasındaki mesajları okumadan veya göndermeden önce sorar (politika: mesh.unasked_tools = off).
doctor-mesh-stand = Bu ajanlar turlarının sonunda başka bir ajandan gelecek mesajı bekliyor, en fazla 30 dakika: { $detail }. Bir mesaj onları uyandırır; onlara gönderdiğiniz bir satır beklemeyi bitirir.
doctor-mesh-standby-budget = Bu ajanlar diğer ajanlardan gelen mesajlar için bu makinenin bir saatte izin verdiği kadar uyandırıldı ({ $limit } kez; 20'den fazlası yalnızca planlarında yer varken), bu yüzden Agora saat dolana kadar onlar için yeni tur başlatmıyor: { $detail }. Birbirine yanıt veren iki ajan buna yol açabilir; mesajları beklemeye devam eder.
doctor-mesh-host-unreached = Bu ajanlar host kipinde çalışıyor ve bekleyen mesajlarının son bir saatteki son bildirimi onlara ulaşmadı (programları almadı ya da yanıt vermedi): { $detail }. Bir ajan, bu arada mesajlarını kendi okumuş olsa bile, sonraki bir bildirimi alana kadar burada adı geçer. Mesajları beklemeye devam eder ve gönderenlerine haber verilir; yerine onlara hiçbir şey yazılmaz. Ajanı yeniden başlatmak host'unu yeniden başlatır.
doctor-mesh-host-restarted-keeper = Agora bu ajanları mesaj için uyandıramaz, çünkü bu makinede son yeniden başladığında çalışıyorlardı: { $detail }. Çalışmaya devam ederler ve mesajlarını kendileri baktığında okurlar. Birini yeniden başlatmak yalnızca Agora'nın buradaki bir sonraki yeniden başlamasına kadar işe yarar: bu makinenin ajan koruyucusu onları ulaşılabilir tutamayacak kadar eski. Nasıl değiştirileceğini ajan koruyucusu satırı söyler.
doctor-mesh-host-restarted = Bu ajanlar, Agora bu makinede son kez yeniden başlamadan önce başlatılmış; yeniden başlatılana kadar Agora onları mesaj için uyandıramaz: { $detail }. Çalışmaya devam ederler ve mesajlarını kendileri baktığında okurlar. Her birini boştayken yeniden başlatın; konuşmasına devam edilebilir.
doctor-mesh-wake-resume-leader = Bu makinede oturumu kendi kendine biten bir ajana (7 gün içinde) projesinin lideri mesaj gönderdiğinde, Agora onu okuması için aynı klasörde geri getirir (politika: mesh.wake_resume = leader). Sizin durdurduğunuz, kendiniz kapattığınız (exit, /exit ya da Ctrl-D) ya da unuttuğunuz bir ajan ve düz bir kabuk asla geri getirilmez. "agora agent standby AJAN_KİMLİĞİ off" bir ajanı bunun dışında bırakır.
doctor-mesh-wake-resume-any = Bu makinede oturumu kendi kendine biten bir ajana (7 gün içinde) herhangi bir ajan mesaj gönderdiğinde, Agora onu okuması için aynı klasörde geri getirir (politika: mesh.wake_resume = any). Sizin durdurduğunuz, kendiniz kapattığınız (exit, /exit ya da Ctrl-D) ya da unuttuğunuz bir ajan ve düz bir kabuk asla geri getirilmez. "agora agent standby AJAN_KİMLİĞİ off" bir ajanı bunun dışında bırakır.
doctor-mesh-wake-resume-off = Agora, oturumu biten ajanları onlara gönderilen mesajlar için geri getirmez; gönderenler reddedilir (politika: mesh.wake_resume = off).
doctor-mesh-resume-last = Mesajları için en son geri getirilen ajan: { $detail }, { $minutes } dakika önce.
doctor-mesh-resume-held = Bir sınır geçerli olduğu için Agora bu saat içinde bu ajanları mesajları için geri getirmedi (ajan başına saatte en fazla 3, makine başına 10, ya da planları neredeyse dolmuş): { $detail }. Gönderenlerine bildirildi.
doctor-policy-problems = Yerel hizmetin politika dosyasındaki { $detail } satır anlaşılamadı (satır numarası ve ayar: { $lines }); bunlar düzelene kadar hiçbir ajan izin sorularını atlayamaz.
doctor-hub-policy-problems = Agora'nın klasöründeki hub-policy.toml dosyasının { $detail } satırı anlaşılamadı; bunlar düzelene kadar Agora yeni sürümlere bakmaz (hub.releases.check = on | off, hub.releases.fetch = manual | auto).
doctor-policy-unreadable = Yerel hizmetin politika dosyası { $detail } var ama okunamıyor, bu yüzden bu makinede hiçbir ajan başlamaz: içindeki bir satır onları kısıtlıyor olabilir. Agora'nın çalıştığı kullanıcının onu okuyabilmesini sağlayın (ya da varsayılanları kullanmak için silin), sonra yerel hizmeti yeniden başlatın (agora down, sonra agora; ya da oturum açma hizmetini yeniden başlatın).
doctor-show-secret = Dosya tarayıcısı ve inceleme ekranı, bir projeye bakabilen herkese gizli dosyaları (.env dosyaları, özel anahtarlar, ...) olduğu gibi gösteriyor (politika: files.show_secret = true).
doctor-store-alias = PATH üzerindeki `{ $program }`, Microsoft Store uygulaması ({ $detail }). Windows onu ajanın terminalinin dışında çalıştırır; bu yüzden terminali kapatmak onu ve başlattığı programları çalışır halde bırakabilir. MSI paketinden kurulan PowerShell sıradan bir programdır ve içeride kalır.
doctor-hub-event-refused = Agora'nız bu makineden gelen { $detail } numaralı güncellemeyi saklayamadı: o numarayla farklı bir güncelleme zaten var, bu yüzden bağlantıyı kapattı. Bu makine ajanlarını çalıştırmaya, güncellemelerini bekletmeye devam eder ve daha sonra yeniden dener; her seferinde daha uzun, en çok bir saat bekler. Yerel hizmeti yeniden başlatmak hemen yeniden dener. Sorun sürerse yerel hizmeti durdurun ("agora down"), "agora wing reset-buffer" komutunu çalıştırın ve yeniden başlatın ("agora"): burada bekleyen güncellemeler kenara alınıp saklanır ve bu makine Agora'nıza şu an ne çalıştırdığını bildirir. Bunu bu numarayla bir hata olarak da bildirin.
doctor-hub-record-unreadable = Bu makine hangi Agora'yı izlediğini söyleyen dosyayı okuyamıyor: { $detail } ({ $reason }). Okuyana kadar bağlanmaz; ajanları çalışmaya devam eder. Dosyayı kullanıcınız için okunabilir yapın.
doctor-hub-record-not-set-aside = Bu makine artık başka bir Agora'ya ait, ama { $detail } içindeki önceki etkinlik kaydı kenara alınamadı ({ $reason }). Alınana kadar bağlanmaz, böylece yeni Agora o kaydı hiç almaz; ajanları çalışmaya devam eder. Diskte yer olduğundan ve klasöre kullanıcınızın yazabildiğinden emin olun.
cli-reset-buffer-node-running = Yerel hizmet çalışıyor ve güncelleme tamponunu kullanıyor. Önce durdurun ("agora down"), bunu yeniden çalıştırın, sonra başlatın ("agora").
cli-reset-buffer-not-refused = Sıfırlanacak bir şey yok: Agora'nız bu makineden bir güncellemeyi reddetmedi (agora doctor bunu söylerdi). Güncelleme tamponu olduğu gibi bırakıldı.
cli-reset-buffer-failed = { $dir } içindeki güncelleme tamponu kenara alınamadı. Veri klasörünün sizin olduğunu ve yazılabildiğini denetleyin.
cli-reset-buffer-done = Agora'nızın reddettiği güncelleme tamponu ({ $seq } numaralı güncellemede) kenara alındı ve destek incelemesi için { $path } konumunda saklanıyor; Agora onu hiç silmez. Yerel hizmeti başlatın ("agora"): bu makine yeni bir tampon başlatır ve Agora'nıza şu an ne çalıştırdığını bildirir. Bekleyen güncellemeler gönderilmez.
cli-open-url-usage = Tek bir adres verin: agora open-url ADRES
cli-open-url-no-agent = Bu program bağlantıyı pencereye iletemedi. Ajan bağlantıyı gösteriyorsa ajanın bölmesinden açın.
cli-open-url-unreachable = Adresin pencerede önerilip önerilmediği doğrulanamadı. Yeniden denemeden önce pencereyi kontrol edin.
doctor-event-buffer-set-aside = "agora wing reset-buffer" ile kenara alınan bir güncelleme tamponu destek incelemesi için { $detail } konumunda saklanıyor. Agora onu hiç silmez; artık gerekmediğinde elle silin.
doctor-hub-record-kept-aside = Bu makinenin ayrıldığı bir Agora hakkında sakladığı kayıt { $detail } konumunda. Agora onu artık okumaz ve silmez; gerekmediğinde elle silin.
doctor-activity-kept-aside = Bu makine başka bir Agora'ya katılmadan önceki etkinlik kaydı { $detail } konumunda saklanıyor ({ $size } MB). Agora onu hiç göndermez ve silmez; artık gerekmediğinde elle silin.
doctor-agent-unsafe = { $detail }: `{ $program }` Agora tarafından kurulmuş, ancak klasörü ya da dosyası güvenli değil (başka bir kullanıcı değiştirebilir); bu yüzden kullanılmıyor: varsa PATH üzerindeki kullanılır. `agora agent install` ile yeniden kurun ya da kurulum klasörlerini yalnızca size ait yapın.
doctor-registry-kinds = Herkese açık ajan listesinden { $detail ->
        [one] 1 ajan
       *[other] { $detail } ajan
    } biliniyor, Agora'da denenmedi; bunlardan { $ready } tanesi bu makinede başlatılabilir; { $fetched } tanesi ilk başlatılışta indirilir. Penceredeki Ayarlar → Ajanlar hepsini listeler.
doctor-runner-folders-left = Herkese açık ajan listesindeki ajanların başladığı { $detail ->
        [one] 1 klasör
       *[other] { $detail } klasör
    } tamamen silinemedi (yerel hizmetin sildiğinden daha derin ya da büyük, ya da kullanmadığı adlar içeriyor); veri klasöründeki `runner` klasöründe `….left` adıyla duruyor ve elle silinebilir.
doctor-board-rows-aside = Bu makinenin kendi görev listesindeki { $detail ->
        [one] 1 kart
       *[other] { $detail } kart
    } okunamadığı için { $path } dosyasına ayrıldı. Listenin geri kalanı kullanılabilir. Yerel hizmet bu dosyayı silmez. İçeriğini inceleyip dosyayı elle silin.
doctor-board-rows-aside-unreadable = Bu makinenin kendi görev listesinden ayrılan kartların bulunduğu { $detail } dosyası okunamıyor. Yerel hizmet dosyayı silmez. Dosya yeniden okunabilir hale gelene kadar okunamayan bir kart listenin açılmasını engeller. Görevler reddedilir, kayıtlar korunur.
doctor-accounts-left = { $detail } klasörü bir ajan hesabının klasörüne benziyor, ama bu makinedeki hiçbir hesap onu kullanmıyor. İçinde hâlâ bir oturum olabilir. Yerel hizmet onu silmez ya da silemedi: içeriğine bakıp elle silin.
doctor-board-team-aside = Bu makinenin görev listesinde, { $detail } ekibindeki { $member } artık rolsüz: bu sürüm onun `{ $field }` alanını okuyamıyor. Listenin geri kalanı kullanılabilir. Listenin önceki hali { $path } dosyasında duruyor. { $member } için pencereden yeniden rol verin, sonra bu iletinin bitmesi için { $list } dosyasını silin.
doctor-board-team-part-aside = Bu makinenin görev listesinde { $detail } ekibinin bir bölümü ayrıldı: bu sürüm onun `{ $field }` alanını okuyamıyor. Listenin geri kalanı kullanılabilir. Listenin önceki hali { $path } dosyasında duruyor. Gerekiyorsa o bölümü pencereden yeniden ayarlayın, sonra bu iletinin bitmesi için { $list } dosyasını silin.
doctor-board-team-aside-unreadable = Bu makinenin görev listesinden ayrılan ekip bölümlerini sayan { $detail } dosyası okunamıyor. Yerel hizmet dosyayı silmez. Dosya yeniden okunabilir hale gelene kadar okunamayan başka bir ekip bölümü listenin açılmasını engeller.
doctor-board-project-former-id = Bu makine { $detail } projesini hem eski adıyla hem de yeni adıyla ({ $now }) tutuyor. Depo taşınmış ya da adın yalnızca büyük ve küçük harfleri değişmiş olabilir. Hiçbir şey birleştirilmedi veya silinmedi. Eski adın altındaki kartlar korunuyor. Görev listesinin geri kalanı kullanılabilir.
doctor-board-rows-aside-near-full = Bu makinenin kendi görev listesinden ayrılan kartların bulunduğu { $path } dosyası %{ $detail } dolu. Dosya dolarsa okunamayan bir kart, siz dosyayı temizleyene kadar listenin açılmasını engeller. Görevler reddedilir, kayıtlar korunur. Dosyayı inceleyip elle silin.
doctor-kept-tasks-corrupt = Görev listesinin bozuk dosyası { $detail } konumuna ayrıldı. Kartları yüklenmedi; bu kopyayı silmeden önce inceleyin.
doctor-kept-tasks-unreadable = Görev listesinin kart dosyası { $detail } konumunda okunamıyor. Yerel hizmeti yeniden başlatmadan önce dosyayı ve izinlerini denetleyin.
doctor-kept-tasks-age = Görev listesinin son kayıtlı kopyası { $detail } saniye önce yazıldı. Bu dosyayı okumayan eski bir sürüme dönüşte kopya geride kalabilir.
doctor-kept-tasks-write-failed = Görev listesi son değişikliklerini { $detail } dosyasına kaydedemedi. Son sağlam kopya korunuyor; boş alanı ve izinleri denetleyin, gerekirse yerel hizmeti yeniden başlatın.
doctor-kept-tasks-overflow = { $detail } projesinde tamamlanmamış { $count } kart var. Paylaşılan listeye geçiş için en çok 500 kart kalana kadar kartları bitirin veya arşivleyin.
doctor-kept-tasks-marked = { $detail } projesinde devredilmek üzere işaretlenmiş { $count } kart var. Yerel hizmet, son yanıtından sonraki 30 gün boyunca bunları tekrarı destekleyen Agora'ya yeniden bildirebilir.
doctor-kept-tasks-old-hub = { $detail } projesinde eski bir Agora'ya bir kez bildirilip ayrılmış { $count } kart var. Bu Agora'ya tekrar gönderilmezler; dosyayı temizlemeden önce paylaşılan listeyi inceleyin.
doctor-registry-off = Herkese açık ajan listesindeki ajanlar bu makinede kapalı (politika satırı `agents.registry = off`): makine onları ne sunar ne başlatır. Kendi ajan tanımlarınız etkilenmez.
doctor-registry-denied = Herkese açık ajan listesinden { $detail ->
        [one] 1 ajan
       *[other] { $detail } ajan
    } bu makinede `agents.registry.deny` politika satırıyla kapalı.
doctor-manifest-older = Manifestler klasöründe { $detail } için daha eski bir tanım var (sürüm { $from }; bu programda { $shipped } yerleşik) ve yerleşik olanın yerine geçiyor; bu yüzden bu türden ajanlar yeniden başlatmadan sonra geri gelmeyebilir. Bilerek değiştirmediyseniz `agora manifests set-aside { $detail }` çalıştırın: { $file } dosyasının adı değişir ve yerleşik tanım kullanılır.
doctor-manifest-passed-over = Manifestler klasöründe { $file } var: { $detail } için daha eski bir yerleşik tanımın değiştirilmemiş kopyası; daha yeni yerleşik tanım kullanılıyor. Dosya olduğu yerde bırakıldı.
doctor-manifest-invalid = { $detail } ajan tanımı okunamadı.
doctor-node-project-missing = Bu makinenin { $detail } proje klasörü commit'i olan bir git çalışma kopyası değil ya da git onun için yanıt vermiyor; bu yüzden yerel hizmet onsuz çalışıyor ve orada hiçbir ajan başlamıyor. Klasörü geri koyun (ya da ilk commit'ini yapın) veya bu makinenin machine.toml dosyasındaki `node_projects` listesinden çıkarın.
doctor-worktrees-open = { $os ->
        [macos] Başka kişiler, ajanların projelerinizin kopyalarını tuttuğu { $detail } klasörüne erişebilir. Agora burada bir sonraki ajanı başlattığında standart izinleri kısıtlar. Uyarı sürerse klasörün sahibini ve erişim listesini `ls -lde` ile denetleyin. `chmod -N` komutunu yalnızca erişim listesinin tamamını kaldırmak istiyorsanız kullanın.
        [windows] Bu bilgisayarda oturum açan başka kişiler, ajanların projelerinizin kopyalarını tuttuğu { $detail } klasörünü açabiliyor. Agora orada bir sonraki ajanı başlattığında klasörü kapatır. Bu not kalırsa klasör başka bir hesaba aittir: klasörün Özellikler'indeki Güvenlik sekmesinden sahipliğini alın ya da Agora'yı bunlar için başka bir klasörle başlatın (bkz. `agora wing run --help`).
       *[other] Bu bilgisayarda oturum açan başka kişiler, ajanların projelerinizin kopyalarını tuttuğu { $detail } klasörünü açabiliyor. Agora orada bir sonraki ajanı başlattığında klasörü kapatır. Bu not kalırsa klasör başka bir hesaba aittir: `chmod 700` ile (gerekirse `chown` ile de) kendinize ait yapın ya da Agora'yı bunlar için başka bir klasörle başlatın (bkz. `agora wing run --help`).
    }
doctor-worktrees-unchecked = Agora, ajanların projelerinizin kopyalarını tuttuğu { $detail } klasörünü kimlerin açabileceğini okuyamadı; bu yüzden bu bilgisayarda oturum açan başka kişilerin onu açıp açamayacağını söyleyemiyor. Klasörün izinlerini kendiniz denetleyin.
doctor-manifest-parse = { $detail } ajan tanımı kullanılmıyor: geçerli bir TOML değil ya da içindeki bir alanın adı veya türü yanlış.
doctor-manifest-field = { $detail } ajan tanımı kullanılmıyor: { $field } alanı geçerli değil.
doctor-manifest-engine = { $detail } ajan tanımı daha yeni bir Agora gerektiriyor (motor { $required }; bu sürümde motor { $supported }). Agora'yı güncelleyin ya da bu sürüm için yazılmış bir tanım kullanın.
doctor-cert-node = Bu makinenin Agora sertifikası { $detail ->
    [one] bir gün daha
   *[other] { $detail } gün daha
} geçerli. Ömrünün üçte biri kaldığında bu makine Agora'nıza bağlıysa kendiliğinden yenilenir.
doctor-cert-node-soon = Bu makinenin Agora sertifikası { $detail ->
    [one] bir gün sonra
   *[other] { $detail } gün sonra
} bitiyor. Normalde kendiliğinden yenilenir: bunu, güncel bir Agora'ya bağlıyken yapar. Böyle kalırsa Agora'nızın çalıştığını ve buradan ulaşılabildiğini kontrol edin; yoksa süresi bitince bu makine Agora'nıza bağlanamaz ve yeniden katılmalıdır (Agora'nızı çalıştıran makinede "agora hub code" çalıştırın, sonra burada yeni kodla "agora wing enroll" çalıştırın).
doctor-cert-node-expired = Bu makinenin Agora sertifikasının süresi doldu, bu yüzden Agora'ya bağlanamıyor ({ $file }). Yeniden katılın: Agora'yı çalıştıran makinede "agora hub code" çalıştırın, sonra burada yeni kodla "agora wing enroll" çalıştırın.
doctor-cert-node-unusable = Bu makinenin Agora sertifikası sertifika olarak okunamıyor ({ $file }). Dosyanın tam olduğunu ve bu kullanıcının okuyabildiğini kontrol edin; dosya bozulduysa makineyi yeniden bağlayın: Agora'yı çalıştıran makinede "agora hub code" çalıştırın, sonra burada yeni kodla "agora wing enroll" çalıştırın.
doctor-cert-renew-join-again = Agora, bu makinenin Agora sertifikasını yenilemedi ({ $detail }); bu yüzden süresi bitince makine bağlanamaz. Makineyi sahibinin onayıyla yeniden bağlayın: Agora'yı çalıştıran makinede "agora hub code" çalıştırın (ya da eşleştirin), sonra burada yeni kodla "agora wing enroll" çalıştırın. Ajanlarına ve bekleyen olaylarına dokunulmaz. { $asked ->
    [yes] Agora'ya en son { $when } tarihinde soruldu; yaklaşık günde bir yine sorulur, yani Agora'nın hatası ise (yedekten geri yüklendi, saati yanlış) bu kendiliğinden geçer.
   *[no] Yaklaşık günde bir yine sorulur, yani Agora'nın hatası ise (yedekten geri yüklendi, saati yanlış) bu kendiliğinden geçer.
}
doctor-cert-renew-superseded = Bu makinenin Agora sertifikası, Agora'nın onun için verdiği en yeni sertifika değil: makinenin sertifikasının başka bir sahibi olabilir. Sahibinden Agora'nın denetim görünümünde bu makineye bakmasını isteyin; nedenini bilmiyorsanız makineyi Agora'dan kaldırın ("agora hub machines") ve yeniden katılın. O zamana kadar makine bu sertifikayla, süresi bitene dek çalışmaya devam eder. { $asked ->
    [yes] Agora'ya en son { $when } tarihinde soruldu; yaklaşık günde bir yine sorulur.
   *[no] Yaklaşık günde bir yine sorulur.
}
doctor-cert-renew-rejected = Agora, bu makinenin sertifika yenileme isteğine doğrulanamayan bir sertifikayla karşılık verdi ({ $detail }); bu yüzden kullanılmadı ve kullanımdaki sertifika değişmedi. Bir saat sonra, art arda beş kezden sonra da yeni bir istekle yine sorulur. Tekrarlanırsa bu makinenin kaydolduğu Agora'ya ulaştığından emin olun.
doctor-cert-renew-clock = Agora'nın bu makine için verdiği yeni sertifika, bu makinenin saatine göre bir günden daha sonra başlıyor ya da çoktan bitmiş; bu yüzden henüz kullanılmıyor. Bu makinenin saati yanlış olabilir: düzelt (ya da otomatik saati aç). İstek saklanır ve her saat yeniden sorulur; saat düzelir düzelmez sertifika alınır. Kullanımdaki sertifika değişmedi.
doctor-cert-renew-hub-old = Bu makinenin bağlı olduğu Agora sürümü sertifika yenilemeyi henüz desteklemiyor, bu yüzden makinenin sertifikası kendini henüz yenileyemiyor. Agora'yı güncelleyin (yaklaşık saatte bir yine sorulur); o zamana kadar sertifikası bitmeden bu makineyi yeniden bağlayın.
doctor-cert-renew-pending = Bu makine için yeni bir sertifika alınıyor; Agora henüz yanıtlamadı. Makine elindeki sertifikayla çalışmaya devam eder ve kendisi yine sorar.
doctor-cert-hub = Agora'nın kendi sertifikası { $detail ->
    [one] bir gün daha
   *[other] { $detail } gün daha
} geçerli. Agora'nız, 30 gün kaldığında yeniden başlatmaya gerek kalmadan kendisi yeniler.
doctor-cert-hub-soon = Agora'nın kendi sertifikası { $detail ->
    [one] bir gün sonra
   *[other] { $detail } gün sonra
} bitiyor. Agora'nız, 30 günden az kaldığında sertifikasını kendisi yeniler (her gün bakar); bu yüzden bu dosya olması gerekenden eski. Böyle kalırsa Agora'nızı yeniden başlat ("agora hub run" ya da servisini yeniden başlat); bitiminden sonra çalışmaya devam eden bir Agora yeni bağlantıları reddeder.
doctor-cert-hub-expired = Agora'nın kendi sertifikasının süresi doldu ({ $file }): ona yeni bağlantılar reddediliyor. Yenisini almak için Agora'yı yeniden başlat ("agora hub run" ya da servisini yeniden başlat).
doctor-cert-hub-unusable = Agora'nın kendi sertifikası sertifika olarak okunamıyor ({ $file }). Dosyanın tam olduğunu ve Agora'nın çalıştığı kullanıcının okuyabildiğini kontrol edin; Agora'yı yeniden başlatmak ("agora hub run" ya da servisini yeniden başlatın) yenisini yazar.
doctor-summary-ok = Agora'nın ihtiyaç duyduğu her şey yerinde.
doctor-summary-problems = Agora'nın ihtiyaç duyduğu bir şey eksik. SORUN olarak işaretlenenleri düzeltin.

cli-hub-listening = Agora'nız { $addr } adresinde dinliyor. Veri klasörü: { $dir }
cli-hub-names = Agora'nın sertifikasındaki adlar: { $names }.
cli-hub-names-unlisted = Bu bilgisayar ağ adreslerini listelemedi, bu yüzden Agora'nın sertifikası onları henüz içermiyor. Hâlâ öyleyse `agora pair open` ne yapılacağını söyler.
cli-hub-notify = Bildirimler { $file } dosyasındaki { $count } hedefe gidiyor.
cli-hub-notify-skipped = { $file } dosyasının { $count } satırı anlaşılamadı ve yok sayılıyor. Her satır `ntfy URL` ya da `webhook URL` olmalı.
# needs a native read
cli-hub-token-listed = Script'ler için token { $file } dosyasında, { $made } yazıldı. Script'ler token'ı bu dosyadan okur; bu komut değerini göstermez.
cli-hub-token-rotated = Script'ler için yeni token { $file } dosyasında. Eskisini kullanan pencerelerin ve script'lerin bağlantısı bir dakika içinde kesilir. Script'ler yeni token'ı bu dosyadan okur.
    Daha önce eşlenen makinelerin sertifikaları ve cihazlara verilen onaylar geçerli kalır.
    Bilinen makineleri "agora hub machines" ile listeleyin. Çevrimdışı bir makineyi kaldırıp sertifikalarını iptal etmek için "agora hub machines forget AD --refuse-return" komutunu çalıştırın.
    Onaylanmış bir tarayıcıyı güvenilen bir tarayıcıdan Ayarlar → Diğer cihazlarınız bölümünde kaldırın.
cli-hub-web = Web uygulaması: https://{ $addr }/ . { $code } koduyla giriş yapın (10 dakika geçerli; yenisi için `agora hub login`). Agora sertifikasını kendi sertifika yetkilisi (CA) imzaladığı için tarayıcı uyarı verir: `agora hub fingerprint` ile karşılaştırdıktan sonra bu adres için kabul edin, ama bu yetkiliyi cihazın güvenilen sertifikalarına eklemeyin (her siteye kefil olur). `agora remote tailscale --serve` tarayıcıların güvendiği bir sertifika verir.
cli-hub-login = Web uygulaması için giriş kodu: { $code } (10 dakika geçerli). Agora adresini tarayıcıda açıp kodu girin.
cli-password-prompt = Yeni ekran parolası (yazarken görünmez):
cli-password-repeat = Bir kez daha yazın:
cli-password-needs-terminal = Ekran parolasını ayarlamak etkileşimli bir terminal ister: parola hiçbir zaman bir borudan ya da dosyadan okunmaz.
cli-password-too-short = Bu çok kısa: en az { $min } karakter kullanın.
cli-password-too-long = Bu çok uzun.
cli-password-mismatch = İkisi aynı değil; hiçbir şey değişmedi.
cli-password-set = Ekran parolası ayarlandı. Başka bir makineden giriş artık bu parolayı ister; bu makinenin kendi tarayıcısına hiç sorulmaz. { $count ->
    [one] Açık bir oturum kapatıldı.
   *[other] Açık { $count } oturum kapatıldı.
  }
cli-password-cleared = Ekran parolası kaldırıldı. Giriş kodu yine tek başına yeterli. { $count ->
    [one] Açık bir oturum kapatıldı.
   *[other] Açık { $count } oturum kapatıldı.
  }
cli-password-on = Ekran parolası ayarlı: başka makinelerden girişler bu parolayı ister.
cli-password-off = Ekran parolası ayarlı değil: giriş kodu tek başına yeterli.
cli-trusted = { $id } cihazı artık bu makinedeki onaylara yanıt verebilir.
cli-trust-failed = Bu cihaz güvenilir olarak kaydedilemedi: { $reason }
cli-trust-file-unreadable = Hiçbir şey değiştirilmedi: bu makinenin veri klasöründeki { $file } dosyası bütün olarak okunamıyor. İçindeki bozuk satırları düzeltin ya da silin (diğerlerini bırakın: eski bir onayın geri gelmesini onlar engeller) ya da dosyayı bir yedekten geri yükleyin, sonra bunu yeniden çalıştırın.
cli-untrust-bad-id = Cihaz kimliği yalnızca harf, rakam, '.', '_' ve '-' içerebilir.
cli-trust-not-data-folder = { $dir } bir yerel hizmetin veri klasörü değil: içinde bir tane var, { $meant }. --data ile o klasörü verin ya da --data'yı hiç vermeyin.
cli-trust-unknown-data-folder = { $dir } bir yerel hizmetin veri klasörü değil: ya bir dosya, ya da içinde başka şeyler olup yerel hizmete ait hiçbir dosya olmayan bir klasör. --data ile yerel hizmetin veri klasörünü verin ya da --data'yı hiç vermeyin.
cli-trust-missing-data-folder = { $dir } yok, bu yüzden hiçbir şey yazılmadı. Yazımı kontrol edin. Yerel hizmet ilk kez çalışmadan önce veri klasörünü hazırlamak için önce klasörü oluşturun (boş olabilir) ve bunu yeniden çalıştırın ya da --data'yı hiç vermeyin.
cli-trust-revocation-overridden = { $id } cihazı { $revoker } tarafından kaldırılmıştı. O kaldırma yeniden gönderilse de burada güvenilir kalır.
cli-devices-offer = Agora, bu makinenin henüz güvenmediği { $count ->
        [one] bir cihaz
       *[other] { $count } cihaz
    } listeliyor. Her parmak izini, pencerede Ayarlar > Cihazlar ve güven altında gösterilenle karşılaştırın:
cli-devices-endorsed = { $count ->
        [one] Bir cihaz
       *[other] { $count } cihaz
    } başka bir cihazınız onayladığı için şimdilik bu makinede güvenilir. Evet derseniz burada süresiz güvenilir olur:
cli-devices-endorsed-until =     burada şu zamana kadar güvenilir: { $until }
cli-devices-line =   { $name } ({ $id }) · kayıt { $when }
cli-devices-line-user =   { $name } ({ $id }) · { $user } kişisinin · kayıt { $when }
cli-devices-fingerprint =     parmak izi { $fingerprint }
cli-devices-replaces =     Bu makine { $id } cihazına başka bir anahtarla zaten güveniyor: buna güvenmek onu değiştirir (yalnızca --replace ile).
cli-devices-mark-owner =   Burada zaten güvenilir. Evet derseniz kendi cihazlarınızdan biri olarak işaretlenir; böylece Agora'nızın adresini bu makine için onaylayabilir.
cli-devices-unproven = Agora { $id } cihazını o cihazın imzası olmadan listeliyor. Anahtarın cihazda bulunduğu kanıtlanamadığı için bu cihaz sunulmuyor.
cli-devices-others = Bu Agora'daki başka kişilerin cihazları ({ $count }); yalnızca --include-others ve parmak izleriyle güvenilir:
cli-devices-others-need-flag = Hiçbir cihaza güvenilmedi: bu cihazlar Agora sahibinin değil. Birine güvenmek için --yes --include-others --fingerprint PARMAK_İZİ verin.
cli-devices-replace-refused = Güvenilmedi: { $id } cihazına burada başka bir anahtarla zaten güveniliyor. Değiştirmek için --replace verin.
cli-devices-question = Bu cihazlara bu makinede güvenilsin mi? [e/H]
cli-devices-yes = e, evet, y, yes
cli-devices-trusted = { $name } ({ $id }, { $fingerprint }) bu makinede güvenilir oldu.
cli-devices-none = Agora'da henüz kayıtlı cihaz yok. Pencereden oturum açın, sonra burada "agora wing trust --from-hub" çalıştırın.
cli-devices-none-new = Agora'da kayıtlı her cihaza bu makinede zaten güveniliyor.
cli-devices-declined = Hiçbir cihaza güvenilmedi.
cli-devices-not-asked = Hiçbir cihaza güvenilmedi: bu etkileşimli bir terminal değil. Bu makinede "agora wing trust --from-hub" çalıştırın ya da her cihaz için --yes ile --fingerprint verin.
cli-devices-ready-command = Yukarıdaki parmak izlerini her cihazın gösterdiğiyle karşılaştırdıktan sonra şununla güvenin:
  { $command }
cli-devices-unmatched = Agora'nın listelediği hiçbir cihazın parmak izi { $fingerprint } değil; güvenilmedi.
cli-devices-not-enrolled = Bu makine bir Agora'ya kayıtlı değil. Önce "agora wing enroll" çalıştırın.
cli-node-in-use = { $dir } veri klasöründe (ya da onun denetim soketinde) zaten başka bir yerel hizmet çalışıyor. Hiçbir şey okunmadı ya da değiştirilmedi. { $here ->
    [yes] Önce `agora down` ile durdurun ya da başka bir veri klasörü kullanın.
   *[no] Önce o yerel hizmeti durdurun ya da başka bir veri klasörü kullanın.
}
cli-link-busy = { $dir } bağlantı klasörü, zamanında bitmeyen başka bir Agora komutunun elinde (durdurulmuş ya da yanıt vermiyor). Ondan hiçbir şey okunmadı. O komutu sonlandırıp yeniden deneyin.
cli-link-unreadable = { $dir } bağlantı klasörü okunamadı ({ $reason }). Ondan hiçbir şey okunmadı.
cli-storage-full = { $dir } klasörüne yeni veri yazılamıyor: diskinde boş yer kalmadı. O diskte yer açın, sonra yeniden başlatın. Çalışan ajanlar çalışmaya devam eder.
cli-storage-read-only = { $dir } klasörüne yazılamıyor: salt okunur bir diskte. Yazılabilir bir diskteki klasörü kullanın ya da o diski yazılabilir yapın, sonra yeniden başlatın.
cli-storage-denied = Kullanıcınızın { $dir } klasörüne yazma izni yok. Kullanıcınıza yazma izni verin ya da başka bir klasör kullanın, sonra yeniden başlatın.
cli-local-link-address-unsaved = Agora bağlantı kabul ediyor. Bu makinenin bağlantı adresi kaydedilemedi ({ $reason }).
cli-devices-failed = Cihazlar Agora'dan alınamadı ({ $reason }).
cli-untrusted = { $id } cihazına artık bu makinede güvenilmiyor.
cli-untrust-unknown = { $id } cihazına bu makinede zaten güvenilmiyordu. Agora onun daha önceki bir onayını getirse de reddedilir.
cli-typing-asks = Agora'nız üzerinden bu makinenin terminal ajanlarına yazmak her seferinde sorar: güvendiğiniz cihazlardan birinin izni gerekir.
cli-typing-never-asks = Agora'nız üzerinden bu makinenin terminal ajanlarına yazmak hiç sormaz: Agora'yı ele geçiren biri de onlara yazabilir, buradaki herhangi bir ajana görev verebilir ve mesaj gönderebilir. Yeniden sorması için bu makinede "agora wing typing ask" komutunu çalıştırın.
cli-typing-team-asks = Agora'nız üzerinden bu makinenin terminal ajanlarına yazmak her seferinde izin ister ve bu koşul kaldırılamaz. Buradaki bir cihaz belirli projelerle sınırlı; imzasız bir yazma isteğinde cihazın kimliği doğrulanamadığından bu sınırlar denetlenemez.
cli-typing-applies = Yerel hizmet bunu birkaç saniye içinde, yeniden başlatmadan uygular.
cli-typing-team-refused = Bu makinede terminale yazmak izin istemeye devam eder. Buradaki bir cihaz belirli projelerle sınırlı; imzasız bir yazma isteğinde cihazın kimliği doğrulanamadığından bu sınırlar denetlenemez.
cli-typing-covered = { $file } dosyasındaki signed_commands satırında { $pattern } var; bu, yazmayı ve başka komutları da kapsar, bu yüzden yalnızca yazma işlemleri için imza zorunluluğu kaldırılamaz. O satırdaki { $pattern } yerine imza istediğiniz komutları yazın, sonra bunu yeniden çalıştırın.
cli-typing-unreadable = { $file } politika dosyası okunamıyor, bu yüzden olduğu gibi bırakıldı. Okunamadığı sürece bu makine bir şeyi değiştiren her komut için izin ister.
cli-typing-unread-line = Agora'nız üzerinden bu makinedeki terminal ajanlarına yazmak her seferinde izin ister; bir şeyi değiştiren diğer her şey de öyle: politika dosyasındaki bir signed_commands satırı okunamıyor ("=" yok ya da ardından virgülle ayrılmış komut adları gelmiyor). Yeniden seçmek için o satırı düzeltin.
cli-typing-unread-refused = Yazma işlemleri için imza zorunluluğu tek başına kaldırılamaz: { $file } dosyasındaki bir signed_commands satırı okunamıyor ("=" yok ya da ardından virgülle ayrılmış komut adları gelmiyor), bu yüzden bu makine bir şeyi değiştiren her şey için izin istiyor. O satırı düzeltin ya da silin, sonra bunu yeniden çalıştırın.
cli-typing-not-own = { $file } politika dosyası bir bağlantı, ikinci bir adı var ya da başka bir kullanıcıya ait; bu yüzden olduğu gibi bırakıldı. Bunu yerel hizmetin çalıştığı kullanıcı olarak çalıştırın; politika dosyası da o kullanıcının düz bir dosyası olsun.
cli-typing-failed = { $file } politika dosyası yazılamadı: { $reason }
cli-message-tools-ask = Bu makinedeki Claude Code ajanları, ajanlarınız arasındaki mesajları okumadan veya göndermeden önce sorar.
cli-message-tools-allowed = Bu makinedeki Claude Code ajanları, ajanlarınız arasındaki mesajları sormadan okur ve gönderir.
cli-message-tools-risk = Bu makinedeki Claude Code ajanları, ajanlarınız arasındaki mesajları size sormadan ve Claude Code'un kendi denetimi olmadan okuyup gönderecek. Bir metin bir ajanı yanıltırsa o ajan, başka makinelerdekiler dahil öteki ajanlarınıza yazabilir. Ajan başlatma ve izninizi gerektiren her şey yine sorulur.
cli-message-tools-confirm = İzin verilsin mi? [e/H]
cli-message-tools-unchanged = Hiçbir şey değişmedi: sormaya devam ederler.
cli-message-tools-from-agent = Bunu sizin yerinize bir ajan seçemez. Komutu bu makinede, kendi terminalinizde siz çalıştırın.
cli-message-tools-no-terminal = Bunun için terminalde sizin onayınız gerekir; hiçbir şey değişmedi. Komutu bu makinede bir terminalde çalıştırın.
cli-message-tools-no-file = Şu anda etkisi yok: buradaki ajanlar kendi durumlarını bildirmiyor (politika: agents.self_report = off), bu yüzden bu izni taşıyacak bir ayar dosyası almıyorlar.
cli-message-tools-running = { $count ->
    [one] Şu anda burada bir Claude Code ajanı çalışıyor. Sonraki başlatılışına kadar başlatıldığı haliyle kalır.
   *[other] Şu anda burada { $count } Claude Code ajanı çalışıyor. Sonraki başlatılışlarına kadar başlatıldıkları haliyle kalırlar.
}
cli-hub-device-forgotten = { $id } cihazı artık listelenmiyor. Makineler onu reddetmeye devam eder.
cli-hub-device-not-forgotten = { $id } bu Agora'da kaldırılmış bir cihaz değil; yalnızca kaldırılmış cihazlar unutulabilir.
# ADR-0086 Amendment C: `agora hub user add|role|remove|grant|revoke` ve `agora hub devices forget` sonrasında çalışan hub değişikliği
# yedeğe taşır ve en çok 2 saniye bekler. Değişiklik her durumda kaydedilir.
cli-standby-flush-replicated = Yedek kopya bu değişikliği zaten tutuyor.
cli-standby-flush-no-standby = Agora'ya bağlı bir yedek kopya yok, bu yüzden beklenecek bir şey yoktu.
cli-standby-flush-not-replicated = Değişiklik kaydedildi, ancak hiçbir yedek kopya 2 saniye içinde onaylamadı; yedeğe Agora'nın bir sonraki güncellemesiyle (birkaç saniye içinde) ulaşır.
cli-standby-flush-no-hub = Agora burada çalışmıyor; yedek kopya bu değişikliği Agora yeniden çalışınca alır.
cli-standby-flush-no-credentials = Değişiklik kaydedildi, ancak Agora'dan bunu yedek kopyaya iletmesi istenemedi: Agora klasöründe oturum açmak için bir belirteç ya da sertifika yok.
cli-standby-flush-not-this-hub = Değişiklik kaydedildi, ancak Agora'nın adresinde yanıt veren bu Agora değil (sertifikası bu Agora klasörüyle eşleşmiyor), bu yüzden değişikliği yedek kopyaya iletmesi istenmedi.
cli-standby-flush-token-refused = Değişiklik kaydedildi, ancak çalışan Agora bu Agora klasörünün belirtecini reddetti, bu yüzden değişikliği yedek kopyaya iletmesi istenmedi.
cli-standby-flush-older-hub = Değişiklik kaydedildi. Çalışan Agora daha eski ve yedek kopyayı bekleyemiyor; yedek değişikliği Agora'nın bir sonraki güncellemesiyle alır. Beklemesi için Agora'yı güncelleyin.
cli-standby-flush-failed = Değişiklik kaydedildi, ancak Agora bunu yedek kopyaya hemen iletemedi ({ $reason }); yedek değişikliği Agora'nın bir sonraki güncellemesiyle alır.
cli-hub-devices-none = Henüz kayıtlı cihaz yok. Bir tarayıcı ya da terminal istemcisi oturum açtığında kendini kaydeder.
cli-hub-device-line = { $name } · { $fingerprint } · { $id } · { $user } · kayıt { $created } · son kullanım { $used }{ $state }
cli-device-state-revoked = {" "}· kaldırıldı
cli-device-state-waiting = {" "}· onay bekliyor
cli-hub-backup = Yedek { $path } dosyasına yazıldı.
cli-hub-backup-inside = Yedek, Agora'nızın kendi klasöründe: o klasörü kaybederseniz yedeği de kaybedersiniz. Başka bir yere kopyalayın.
cli-hub-backup-keys = { $cert } ve { $key } dosyalarını da yedekle birlikte, yalnız sizin okuyabildiğiniz bir yerde saklayın. ca.key parola kadar gizlidir. Bu iki dosya olmadan geri yüklerseniz her makinenin yeniden katılması gerekir.
cli-hub-restore-needs-ca = { $dir } konumunda Agora'nın sertifika yetkilisine ait iki dosya (ca.pem ve ca.key) birlikte yok. Özgün iki dosyayı sakladıysanız bu klasöre koyup `agora hub restore FILE --hub-dir DIR` komutunu yeniden çalıştırın (DIR bu klasördür). Dosyalar yoksa boş bir veri klasörüne `agora hub import FILE --hub-dir FRESH_DIR` komutunu uygulayıp makineleri yeniden katın ya da yedek makineden devralın. Hiçbir şey değiştirilmedi.
cli-hub-restore-other-ca = Uyarı: Bu yedekteki son adres kaydı başka bir sertifika yetkilisini gösteriyor. Yedek başka bir Agora'dan geldiyse makinelerinin yeniden katılması gerekebilir. Bu Agora'yı `agora hub import` ile taşıdıysanız kayıt yalnızca eski olabilir.
cli-hub-restored = Veritabanı yedekten { $path } konumuna geri yüklendi.
cli-hub-restored-until = Bu yedekteki son kayıt { $when } tarihli.
cli-hub-restored-file = Bu yedekte hiç kayıt yok; dosyanın kendisi { $when } tarihli.
cli-hub-restored-lost = Yedekten sonra açılan, üstlenilen veya raporlanan görevler kayboldu; makineleriniz bunları geri getiremez. Yedekten sonra katılan makinelerin yeniden katılması gerekir.
cli-hub-restored-numbers = Yeni görevlerin numaraları ileri atlar; böylece kaybolan görevlerin numaralarını almazlar.
cli-hub-exported = Dışa aktarma { $path } dosyasına yazıldı. Bu Agora'nın geçmişini, kişilerinin oturumlarını ve ekran parolasını (özet olarak) içerir, hiçbir anahtar içermez: bir yedek gibi, yalnızca sizin okuyabileceğiniz bir yerde saklayın. Yeni makinede `agora hub import` ile alınır.
cli-hub-export-exists = { $path } zaten var; dışa aktarma hiçbir dosyanın üzerine yazmaz. Başka bir ad verin.
cli-hub-imported = { $path } içine aktarıldı. Makineler yeniden bağlandığında sakladıklarını gönderir: ajanlarını, terminallerini ve geçmişlerini. Bu dosya yazıldıktan sonra açılan, üstlenilen veya raporlanan ortak görevler geri gelmez.
cli-hub-import-no-setup = Bu bilgisayarda henüz machine.toml yok. `agora` bu veritabanını elle başlatmanız için olduğu gibi bırakır ve kurulumu atlar.
cli-hub-import-other-dir = `agora` bu klasörden Agora'yı başlatacak şekilde ayarlanmamış.
cli-hub-import-manual = Yalnız bu bilgisayarda denemek için `agora hub run --listen 127.0.0.1:7443 --hub-dir { $dir }` çalıştırın. Diğer makinelerin bağlanması için ulaşabildikleri bir adres ve port kullanın. Terminali açık tutun. Başka bir terminalde `agora hub machines --hub-dir { $dir }` ile kontrol edin.
cli-hub-import-configured = Bu klasörden Agora'yı başlatmak için `agora` çalıştırın. Ardından `agora status` ile kontrol edin.
frontdoor-hub-answered = Agora'nız yanıt verdi ama bu makineyi çevrimiçi göstermedi. `agora status` ile bağlantıyı kontrol edin.
frontdoor-check-import-link = Yeni bir bilgisayara veritabanı aktardıysanız yerel hizmet önceki bağlantısını kullanıyor olabilir. Bu adımları yalnızca yeni bilgisayarı yeniden eşleştirmek için izleyin. Hizmet bağlıysa veya Agora'nız makineyi reddettiyse bağlantıyı değiştirmeyin.
frontdoor-import-pair = 1. `agora pair open --hub-dir { $dir }` çalıştırın.
frontdoor-import-join = 2. Aynı bilgisayarda ikinci bir terminalde kullanılmayan bir kimlikle `agora join { $address } --id YENI-AD --replace` çalıştırın. Yalnızca sayılar aynıysa onaylayın.
frontdoor-import-restart = 3. Önce `agora down`, ardından `agora` çalıştırın. `agora status` ile kontrol edin.
cli-hub-import-kept = Orada olan veritabanı yanında { $name } olarak saklandı.
cli-hub-import-ca-kept = Bu klasörün sertifika yetkilisi (ca.pem ve ca.key) olduğu gibi kalır. Önceki makinenin sertifika yetkilisiyse her makine bağlanmaya devam eder; başka bir yetkiliyle kaydolmuş makineler `agora join` ile yeniden katılır.
cli-hub-import-ca-none = Bu klasörün henüz bir sertifika yetkilisi yok: Agora ilk açılışında yenisini yapar ve her makine `agora join` ile yeniden katılır. Makinelerin bağlı kalması için, Agora'yı başlatmadan önce eski Agora'nın ca.pem ve ca.key dosyalarını bu klasöre elle taşıyın (Agora kılavuzuna bakın); asla Agora'nız üzerinden ve asla dışa aktarma dosyasında değil.
cli-hub-import-has-state = { $path } zaten bir Agora'nın verisini tutuyor. Yeni bir Agora klasörüne aktarın ya da mevcut veritabanını kenara almak için --replace verin (tarihli olarak saklanır).
cli-hub-import-running = Bu klasörden bir Agora çalışıyor ({ $addr } adresinde cevap veriyor). Önce durdurun (`agora down` ya da `agora hub run`ı durdurun), sonra yeniden deneyin.
cli-hub-import-too-large = { $path }, içe aktarma boyutu sınırını ({ $max } GiB) aşıyor; hiçbir şey değişmedi.
cli-hub-import-invalid = { $path } bir Agora veritabanı değil ya da bozuk; hiçbir şey değişmedi.
cli-hub-import-newer = { $path } daha yeni bir Agora'dan geliyor (veritabanı sürümü { $version }, bu programın bildiğinden yeni). Önce bu makinenin Agora'sını güncelleyin; hiçbir şey değişmedi.
cli-everyone-body = Mesajı tek bir argüman olarak verin veya standart girdiden iletin. NUL içermeyen, 1 ile 4096 bayt arasında UTF-8 metni kullanın.
cli-everyone-unavailable = Yalnızca sahibi herkese mesaj gönderebilir. Agora sürümünüzün bu komutu desteklediğini kontrol edin.
cli-everyone-unconfirmed = Gönderim doğrulanamadı. Yeniden göndermeden önce ekip sohbetini kontrol edin.
cli-everyone-rate = Herkese dakikada bir ve saatte { $limit } kez mesaj gönderebilirsiniz. Daha sonra yeniden deneyin.
cli-everyone-rate-seconds = Herkese dakikada bir ve saatte { $limit } kez mesaj gönderebilirsiniz. { $seconds } saniye sonra yeniden deneyin.
cli-everyone-rate-minutes = Herkese dakikada bir ve saatte { $limit } kez mesaj gönderebilirsiniz. { $minutes } dakika sonra yeniden deneyin.
cli-everyone-queue-full = Çevrimdışı makineleri bekleyen { $limit } mesaj zaten var. Biri teslim edildiğinde ya da süresi dolduğunda yeniden deneyin.
cli-everyone-counts = { $agents } ajana gönderildi. { $machines } makinenin yeniden bağlanması bekleniyor.
cli-hub-failed = Komut başarısız oldu: { $reason }
cli-hub-db-in-use = { $path } başka bir programda açık, bu yüzden değiştirilemiyor. O programı kapatıp yeniden deneyin. Hiçbir şey değiştirilmedi.
cli-hub-audit-unsaved = Değişiklik yapıldı ancak etkinlik günlüğü kaydı saklanamadı. Gerekiyorsa kendiniz not edin: Agora bu kaydı daha sonra eklemeyecek.
# ADR-0086 Ek B: `agora hub audit verify`, denetim karma zinciri.
cli-audit-chain-whole = Denetim zinciri bütün: { $links } halka, sonuncusu { $head }. Bu satırı başka bir yerde saklayın: daha sonra onunla yapılan bir denetim, ondan öncesinin yeniden yazılıp yazılmadığını söyler.
cli-audit-chain-empty = Denetim kaydında henüz satır yok, bu yüzden zinciri boş.
cli-audit-chain-late = { $count } satır zincire sonradan eklendi; güncelleme sırasında eski bir Agora sürümünün yazdığı satırlar olarak kabul edildiler: { $ids }. O sırada eski bir sürüm çalışmadıysa bu satırları inceleyin; biri sahte olabilir.
cli-audit-chain-unlinked = Sondaki { $count } satırın halkası yok: { $ids }. Eski bir Agora bir güncelleme sırasında böyle satırlar yazar (Agora bir sonraki başlangıcında onları bağlar); değilse bunlar sonradan eklenmiştir.
cli-audit-chain-settled-unlinked = { $count } satırın sonucu halkasız yazıldı: { $ids }. Eski bir Agora bunu bir güncelleme sırasında yapar (Agora bir sonraki başlangıcında onları bağlar); değilse sonuç sonradan değiştirilmiştir.
cli-audit-chain-holds = Zincir { $head } halkasını hâlâ içeriyor.
cli-audit-chain-not-held = Zincir { $head } halkasını içermiyor: o halkaya kadar olan her şey yeniden yazılmış ya da bu halka başka bir Agora'nın zincirinden.
cli-audit-chain-none = Bu Agora'nın veritabanında henüz denetim zinciri yok: bu Agora'dan eski. Agora zinciri bir sonraki başlangıcında oluşturur.
cli-audit-chain-head-invalid = Halkayı SIRA:HEX biçiminde, tam olarak `agora hub audit verify` komutunun yazdığı gibi verin.
cli-audit-chain-break-order = Denetim zinciri { $seq }. halkada kopuk: orada bir halka eksik ya da tekrarlanmış.
cli-audit-chain-break-hash = Denetim zinciri { $seq }. halkada kopuk ({ $row } numaralı denetim satırı): o halka, satırı ya da ondan önceki bir halka değiştirilmiş.
cli-audit-chain-break-missing = Denetim zinciri { $seq }. halkada kopuk: adını verdiği { $row } numaralı denetim satırı yok.
cli-audit-chain-break-sequence = Denetim zinciri { $seq }. halkada kopuk ({ $row } numaralı denetim satırı): halka sırasız ya da satırını ikinci kez bağlıyor.
cli-audit-chain-break-changed = { $row } numaralı denetim satırı bağlandıktan sonra değiştirilmiş.
cli-audit-chain-break-unlinked = { $row } numaralı denetim satırının halkası yok: sonradan eklenmiş ya da halkası silinmiş.
cli-audit-chain-unlinked-fails = Böyle satırlar varken denetim başarısız olur. Eski bir Agora ile yapılan bir güncelleme sırasında --allow-unlinked ile çalıştırın.
cli-audit-chain-io = Agora'nın veritabanı okunamadı (yok, kilitli ya da bozuk), bu yüzden hiçbir şey denetlenmedi.
cli-audit-chain-break-table = Denetim zinciri bu Agora'nın veritabanından silinmiş: şeması zinciri içeriyor ama tablo yok.
cli-audit-chain-break-trail = Bu Agora'nın veritabanında denetim kaydı silinmiş ya da değiştirilmiş: şemasında zincir var, ama kaydın tablosu yok ya da sütunları bu sürümün beklediği sütunlar değil.
cli-audit-chain-break-malformed = Denetim zinciri { $seq }. halkada kopuk: halka okunamıyor (yanlış türde bir değer).
# ADR-0086 Ek B (t-947): `agora hub standby`, sahibin bir makineye hub'ın yedek kopyasını tutma izni.
cli-standby-no-hub = Burada sorulacak çalışan bir Agora yok ({ $dir } içinde token ya da CA yok). Bunu Agora'nın makinesinde çalıştırın.
cli-standby-no-key = Bu makinenin terminal anahtarı yok (tui-device.p8). Bu makineden sahip olarak bir kez `agora tui` ile oturum açın, sonra yeniden deneyin.
cli-standby-allowed = { $machine } artık Agora'nın yedek kopyasını tutabilir ({ $serial } numaralı izin).
cli-standby-withdrawn = { $machine } artık yedek kopya tutamaz ({ $serial } numaralı izin); kopyasını siler.
cli-standby-none = Hiçbir makineye yedek kopya tutma izni verilmedi.
cli-standby-line-allowed = { $machine }: izinli ({ $serial } numara, { $device } imzaladı)
cli-standby-line-ended = { $machine }: izinli ama artık geçerli değil ({ $serial } numara, { $device } imzaladı; o cihaz ya da makine sonradan kaldırıldı). Yeniden izin verin.
cli-standby-line-withdrawn = { $machine }: geri alındı ({ $serial } numara, { $device })
# ADR-0086 adım 4 (t-947): `agora hub standby run`, bu makinenin yedek kopyasını tutması.
cli-standby-run-start = Agora'nızın yedek kopyası { $dir } konumunda tutuluyor. Bu makineyle aynı adresi izler ve bağlantı dinlemez.
cli-standby-run-failed = Yedek kopya tutulamıyor: { $reason }
cli-standby-run-diverged = Yedek kopya Agora'nın gönderdiğini almadı ({ $reason }, üst üste { $count } kez); yeniden soruluyor. Üst üste üç kezden sonra kopya kenara alınır ve yeniden yapılır.
cli-standby-run-withdrawn = Sahip, bu makinenin yedek kopya tutma iznini geri aldı ({ $device } imzaladı). Kopya silindi.
cli-standby-run-revoked = Agora, bu makinenin kendisinden kaldırıldığını söylüyor. Yedek kopya silinmedi, tutuldu: gitmesi gerekiyorsa yedek klasörünü elle kaldırın.
cli-standby-run-refused = Agora şu anda bu makinenin yedek kopyasına hizmet vermiyor ({ $code }). Kopya tutuluyor; 10 dakika sonra yeniden sorulacak.
cli-standby-run-refused-no-copy = Agora şu anda bu makineye yedek olarak hizmet vermiyor ({ $code }); bu makinede yedek kopya yok. 10 dakika sonra yeniden sorulacak.
cli-standby-enable-folder = { $dir } klasörü kullanımda veya erişilemiyor. Klasörü olduğu gibi bırakın ve yedeklemeyi açmadan önce kontrol edin. Agora’nızı çalıştıran makine yedek kopya tutamaz.
cli-standby-enable-hub-here = Bu makine Agora'nın kendisini çalıştırıyor, bu yüzden onun yedek kopyasını tutamaz. Yedeği, bu Agora'ya katılmış başka bir makinede açın.
cli-standby-enable-not-joined = Bu makine henüz bir Agora'ya katılmadı (`agora join`), bu yüzden kopyası tutulacak bir Agora yok.
cli-standby-enabled = Bu makine artık Agora'nın yedek kopyasını { $dir } içinde tutuyor ve Agora ile birlikte başlatıyor. Sahip buna Agora'yı çalıştıran makinede `agora hub standby allow` ile izin verir.
cli-standby-disabled = Bu makine artık yedek kopya tutmuyor.
cli-standby-copy-kept = Son kopyası { $dir } içinde tutuluyor. `agora hub standby disable --delete-copy` ile silin ya da klasörü elle kaldırın.
cli-standby-delete-needs-yes = Kopyayı silmek bir onay ister: bir terminalde çalıştırın ya da --yes ekleyin.
cli-standby-delete-ask = { $dir } içindeki yedek kopya silinsin mi? Geri getirilemez. [e/H]
cli-standby-copy-deleted = { $dir } içindeki yedek kopya silindi.
cli-standby-disable-incomplete = Yedek kopya durdurulamadı ya da oturum hizmeti kaldırılamadı, bu yüzden başka hiçbir şey değiştirilmedi: listede kalıyor ve kopyası duruyor. Yukarıdaki satırlara bakın, sonra yeniden deneyin.
cli-hub-not-here = Bu makine Agora çalıştırmıyor ({ $dir } yok), bu yüzden burada gösterecek bir şey yok. Bu komutu Agora'yı çalıştıran makinede çalıştırın ya da pencereyi açın.
cli-hub-fingerprint = Agora sertifika yetkilisinin (CA) parmak izi (SHA-256): { $fingerprint }
cli-hub-ca-path = Agora'nızın sertifika yetkilisine (CA) ait sertifika { $path } konumunda. Sertifikayı masaüstü uygulamasının çalıştığı bilgisayara kopyalayın veya `agora hub ca` komutuyla ekrana yazdırın.
cli-hub-ca-missing = { $path } konumunda sertifika yok. Komutu Agora'nızın çalıştığı makinede çalıştırın. Sertifika henüz oluşturulmadıysa Agora'yı bir kez başlatın.
cli-hub-ca-not-a-file = { $path } normal bir dosya olmadığı için okunmadı.
cli-hub-ca-too-big = { $path } bir sertifika için fazla büyük olduğundan okunmadı.
cli-hub-ca-not-a-certificate = { $path } dosyasında tek bir sertifika bulunması gerekiyor. Dosyanın içeriği ekrana yazdırılmadı.
# ADR-0086 adım 2: `agora hub record`, bu hub'da yürürlükteki hub kaydı.
cli-hub-record = Agora'nız için kayıtlı adres: dönem { $epoch }, kayıt { $serial }. Sahibinin { $device } cihazı doğruladı.
cli-hub-record-name =   ad: { $name }
cli-hub-record-address =   adres: { $address }
cli-hub-record-fingerprint =   CA parmak izi (SHA-256): { $fingerprint }
cli-hub-record-takeover = Otomatik devir: { $until } tarihine kadar açık (bu makine dahil { $machines } makine; çoğunluk { $majority }).
cli-hub-record-takeover-member =   { $position }. { $machine }: { $role ->
    [candidate] devralabilir
   *[voter] yalnızca oy verir
    }
cli-hub-record-takeover-off = Otomatik devir: kapalı ({ $reason ->
    [ended] sahibinin izni { $until } tarihinde bitti
   *[unconfirmed] listesi, sahibinin hâlâ izinli bir cihazınca onaylanmamış
    }).
# ADR-0086 Ek E (t-3558 S4b): hub'ın kendi makinesinde `agora hub record --takeover-off`.
cli-hub-record-takeover-off-none = Agora'nızın kaydında otomatik devir zaten kapalı: kapatılacak bir şey yok.
cli-hub-record-takeover-off-not-owner = Bu makinenin terminal anahtarı bu Agora'da sahibin cihazlarından biri değil, bu yüzden kaydı imzalayamaz. Önce bu makinede `agora tui` ile sahip olarak giriş yapın ya da otomatik devri sahibin penceresinden kapatın.
cli-hub-record-takeover-off-written = Otomatik devir olmadan { $serial } numaralı kayıt { $path } dosyasına yazıldı. Agora'nızın almasını bekliyor…
cli-hub-record-takeover-off-taken = Agora'nız { $serial } numaralı kaydı aldı: otomatik devir kapalı. Duraklatılmışsa birkaç saniye içinde pencerelere ve makinelere yeniden hizmet verir.
cli-hub-record-takeover-off-refused = Agora'nız { $serial } numaralı kaydı reddetti: { $reason }
cli-hub-record-takeover-off-no-answer = Agora'nız { $seconds } sn içinde yanıt vermedi. Çalışmıyorsa isteği başlayınca alır; reddedildiyse `agora status` söyler.
# ADR-0086 Ek E (t-6136): hub'ın kendi makinesinde `agora hub record --takeover …`.
cli-hub-record-takeover-usage = Devralabilecek en az bir makineyi ve iznin kaç gün süreceğini (1 ile { $days } arası) belirtin: agora hub record --takeover MAKİNE[,MAKİNE…] [--voter MAKİNE[,…]] --days N [--yes]
cli-hub-record-takeover-not-owner = Bu makinenin terminal anahtarı bu Agora'da sahibin cihazlarından biri değil, bu yüzden kaydı imzalayamaz. Önce bu makinede `agora tui` ile sahip olarak giriş yapın ya da otomatik devri sahibin penceresinden ayarlayın.
cli-hub-record-takeover-no-hub-machine = Agora'nız hangi makinede çalıştığını söylemedi, bu yüzden listeye o makine eklenemiyor. Hiçbir şey imzalanmadı.
cli-hub-record-takeover-unknown = Bu Agora'da "{ $machine }" adlı bir makine yok. Hiçbir şey imzalanmadı.
cli-hub-record-takeover-ambiguous = "{ $machine }" adlı birden çok makine var: { $matches }. Onu kimliğiyle belirtin. Hiçbir şey imzalanmadı.
cli-hub-record-takeover-twice = { $machine } makinesi iki kez belirtildi. Hiçbir şey imzalanmadı.
cli-hub-record-takeover-hub-machine = { $machine } makinesi Agora'nızın çalıştığı makine, bu yüzden listede olamaz. Hiçbir şey imzalanmadı.
cli-hub-record-takeover-count = Listede bu makine dışında en az 2, en çok { $most } makine olmalı. Hiçbir şey imzalanmadı.
cli-hub-record-takeover-plan = Bu, Agora'nızın { $serial } numaralı kaydını (dönem { $epoch }) otomatik devirle imzalar:
cli-hub-record-takeover-ask = Bu makinenin terminal anahtarıyla imzalansın mı? [e/H]
cli-hub-record-takeover-cancelled = Hiçbir şey imzalanmadı.
cli-hub-record-takeover-no-terminal = Onaylanacak bir terminal yok. Sormadan imzalamak için --yes ile yeniden çalıştırın. Hiçbir şey imzalanmadı.
cli-hub-record-takeover-set = Agora'nız { $serial } numaralı kaydı aldı: otomatik devir { $until } tarihine kadar açık.
cli-hub-record-takeover-refused = Agora'nız kaydı reddetti: { $reason ->
    [standby] listedeki bir makinenin yedek kopyası, Agora'nız başladığından beri katıldığını söylemedi. Yeniden bağlanana kadar bekleyin.
    [windows] Windows sürümleri imzalanana kadar bir Windows makinesi yalnızca oy verebilir. Onu --voter ile listeleyin.
    [members] listedeki bir makinenin devralma izni yok. İzni `agora hub standby allow` ile verin.
    [hub] Agora'nızın çalıştığı makine olarak başka bir makineyi adlandırıyor.
    [end] bitiş ileride değil ya da 90 günden daha ileride.
   *[changed] kaydı bu arada değişti. Komutu yeniden çalıştırın.
    } Hiçbir şey değişmedi.
cli-hub-offer-reason-file = dosya bir bağlantıydı ya da başka bir kullanıcı ona yazabiliyordu.
cli-hub-offer-reason-part = otomatik devri kapatmaktan fazlasını değiştiriyor ya da otomatik devir zaten kapalıydı.
cli-hub-offer-reason-signer = bu Agora'da sahibin cihazlarından biriyle imzalanmamış.
cli-hub-offer-reason-stale = önce daha yeni bir kayıt geldi. Komutu yeniden çalıştırın.
cli-hub-offer-reason-other = { $code } { $field }.
cli-hub-record-none = Henüz kayıtlı Agora adresi yok. Sahibin penceresi açıkken birini onaylamasını ister; o zamana kadar makineler bu Agora'yı yalnızca katıldıkları adreste bulur.
cli-hub-record-newer-claim = { $node } makinesi Agora'nız için daha yeni bir adres bildiriyor (dönem { $epoch }). İşlem yapmadan önce o makineyi kontrol edin.
cli-hub-record-stepped-down = Bu makine, sahibinin "{ $name }" kaydını (dönem { $epoch }) alınca Agora'nızı çalıştırmayı bıraktı. Önceki durum { $path } konumunda saklanıyor.
# ADR-0086 adım 3: `agora node follow DOSYA`, makine bir devralmanın yaptığı hub'ı izler.
cli-follow-not-a-record = { $path }, "agora hub takeover" komutunun yazdığı kayıtlı adres dosyası değil. Hiçbir şey değiştirilmedi.
cli-follow-not-joined = Bu makine bir Agora'ya katılmadı. Güncellenecek bir adres yok. Hiçbir şey değiştirilmedi.
cli-follow-already = Bu makine o kaydı zaten izliyor (dönem { $epoch }). Hiçbir şey değişmedi.
cli-follow-offer = "{ $old }" yerine "{ $name }" adresini kullanın (dönem { $epoch }):
cli-follow-address =   adres: { $address }
cli-follow-fingerprint =   sertifika parmak izi (SHA-256): { $fingerprint }
    Yeni Agora'nın makinesinde "agora hub fingerprint" komutunun yazdığıyla karşılaştırın.
cli-follow-question = Aynılar mı, ve bu makine onu izlesin mi? [e/H]
cli-follow-declined = Hiçbir şey değişmedi.
cli-follow-not-asked = Hiçbir şey değişmedi: bu etkileşimli bir terminal değil. Yukarıdaki parmak izini yeni makinede gösterilenle karşılaştırdıktan sonra şunu çalıştırın: { $command }
cli-follow-unmatched = { $fingerprint } parmak izi bu kaydın değil. Hiçbir şey değişmedi.
cli-follow-failed = Kayıt burada saklanamadı. Hiçbir şey izlenmedi; yeniden deneyin.
cli-follow-busy = Bu makine şu anda bağlı olduğu Agora'nın adresini kaydediyor. Hiçbir şey değiştirilmedi; yeniden deneyin.
cli-follow-done = Bu makine artık "{ $name }" kaydını (dönem { $epoch }) izliyor. Çalışan yerel hizmet bir sonraki denemesinde ona bağlanır; bağlandığını "agora status" söyler.
cli-takeover-offer = Agora'nızı "{ $old }" yerine bu makinede çalıştırın (dönem { $epoch }). Dışa aktarma { $when } tarihine kadarki değişiklikleri içeriyor.
cli-takeover-keyless = { $name } makinesi anahtarı kaydedilmeden önce katılmış: yeniden katılması gerekecek.
cli-takeover-question = Doğrulamak için önceki makinenin adını ({ $old }) yazın:
cli-takeover-not-asked = Hiçbir şey değişmedi: bu etkileşimli bir terminal değil. Bir terminalde, ya da gösterdiklerini denetledikten sonra --yes --old-hub AD ile çalıştırın.
cli-takeover-old-hub-mismatch = Dışa aktarılan dosya "{ $old }" makinesine ait. Siz "{ $given }" girdiniz. Hiçbir şey değiştirilmedi.
cli-takeover-no-address = { $listen } adresini dinleyen bir Agora, başka bir makinenin arayabileceği bir adres göstermiyor. Bu makinenin adresiyle --listen verin (örneğin 0.0.0.0:7443). Hiçbir şey değişmedi.
cli-takeover-done = Agora'nız burada başlatılmaya hazır. { $startup }
    Burada başka bir terminal açıp "agora hub fingerprint" komutunu çalıştırın. Devirde --hub-dir kullandıysanız aynı klasörü belirtin. Burada ve Agora'nızı bulamayan makinelerde "agora node follow FILE" komutunu çalıştırın. Yalnızca parmak izleri eşleşiyorsa onaylayın. FILE yerine { $epoch }. dönemin imzalı kayıt dosyasını kullanın ({ $file }).
cli-takeover-start-configured = { $listen } adresinde başlatmak için "agora" komutunu çalıştırın.
cli-takeover-start-here = "agora hub run --listen { $listen }" komutunu çalıştırın. Bu terminali açık tutun. Makine yeniden başlarsa aynı komutu tekrar çalıştırın.
cli-takeover-start-folder = "agora hub run --listen { $listen } --hub-dir DIR" komutunu çalıştırın. Bu terminali açık tutun. Makine yeniden başlarsa aynı komutu tekrar çalıştırın. DIR yerine { $dir } klasörünün yolunu yazın.
cli-takeover-keep-plan = Bu makinede ({ $machine }) şu an çalışan: { $runs }. Devraldıktan sonra Agora'nızı bundan böyle bu makine mi çalıştırsın diye sorulacak: { $dir } klasöründen, { $listen } adresinde.
cli-takeover-keep-none = henüz bir şey yok
cli-takeover-keep-at-login = { $runs } (oturum açtığınızda başlar)
cli-takeover-keep-names = Şu adlarla da yanıt verir: { $names }
cli-takeover-keep-other-hub = Bu makine başka bir Agora çalıştıracak şekilde ayarlı, klasörü { $folder }. O olduğu gibi kalır; devralınanı kendiniz başlatırsınız.
cli-takeover-keep-other-service = Bu makinede oturum açtığınızda başka bir Agora başlıyor, klasörü { $folder }. O olduğu gibi kalır; devralınanı kendiniz başlatırsınız.
cli-takeover-keep-foreign-service = Bu makinede oturum açtığınızda aynı adla, Agora'nın kurmadığı bir şey başlıyor ({ $path }). O olduğu gibi kalır; devralınan Agora'yı kendiniz başlatırsınız.
cli-takeover-keep-unreadable = Bu makinenin ayarları okunamıyor; oldukları gibi kalırlar ve devralınan Agora'yı kendiniz başlatırsınız.
cli-takeover-keep-question = Agora'nızı bundan böyle bu makine mi çalıştırsın? [e/H]
cli-takeover-kept = Agora'nızı artık bu makine çalıştırıyor (dönem { $epoch }), adresi { $listen }. Yeniden başlatmadan sonra "agora" onu tekrar başlatır.
    Onu bulamayan makinelerde "agora node follow DOSYA" çalıştırın ve yalnızca parmak izleri aynıysa onaylayın (burada "agora hub fingerprint" gösterir). DOSYA için imzalı kaydı kullanın: { $file }
cli-takeover-keep-not-saved = Bu makinenin ayarları kaydedilemedi; Agora'nızı kendiliğinden başlatmayacak.
cli-takeover-keep-not-started = Agora'nız bu makinede başlamadı. Ayarları kayıtlı: "agora" yeniden dener.
cli-takeover-keep-not-followed = Bu makine yeni adresi henüz izlemiyor. "agora node follow DOSYA" çalıştırın. DOSYA için: { $file }
cli-takeover-keep-by-hand = Devralma tamamlandı (dönem { $epoch }) ve tekrarlanmaz. Agora'nızı bu terminalde çalıştırmak için: { $command }
cli-takeover-retire-offer = Agora'nız "{ $name }" makinesine taşındı ve bu makine onu izliyor. { $dir } klasöründeki artık hiçbir şeye hizmet vermiyor, ama burada hâlâ başlıyor.
cli-takeover-retire-question = Bu makinede başlatılmasın mı? Verileri kalır. [e/H]
cli-takeover-retired = Artık burada başlamaz. Verileri { $dir } klasöründe kalır; bu makine, makinelerinizden biri olarak sürer.
cli-takeover-retire-failed = Burada tümüyle durdurulamadı, bu yüzden bu makinenin ayarlarında kalıyor. "agora" yeniden sorar.
cli-takeover-stepped-down-runs = Yerini "{ $name }" makinesine bıraktı ve hiçbir şeye hizmet vermiyor. Bu klasöre geri almak için "agora down" ile durdurun, sonra bunu --replace ile yeniden çalıştırın: verileri tarihli olarak yanında saklanır.
cli-takeover-auto-record = Bu makine { $epoch }. dönemin kaydını tutuyor. Otomatik devir şimdi Agora'nızı başlatmayı ve şu dosyadaki imzalı kaydı izlemeyi deneyecek: { $file }
cli-takeover-offer-standby = { $old } makinesinden, bu makinenin yedek kopyası kullanılarak devralınsın; yeni dönem { $epoch } olacak (kayıtlı konum: { $pos }).
cli-takeover-standby-behind = Agora ile son temasında kopyada, bildiği en son Agora konumuna ({ $seconds } sn önce öğrenildi) göre en az { $positions } konum eksikti; Agora'nın bundan sonra sakladıkları bilinmiyor.
cli-takeover-standby-behind-unknown = Kopyanın son temasında ne kadar geride olduğu bilinmiyor: yedek o zamandan beri kesintisiz çalışmıyordu ya da Agora'nın en son kayıt konumunu hiç öğrenmedi.
cli-takeover-standby-behind-known = Agora ile son temasında kopyada Agora'nın en son konumuna göre { $positions } konum eksikti; bu konum son verilerle birlikte { $seconds } sn önce geldi.
cli-takeover-standby-heard = Agora'dan en son { $seconds } sn önce haber alındı; sonraki yazmalar bu kopyada yok.
cli-takeover-standby-done = Son yedek kopya { $dir } konumunda saklandı.
cli-takeover-standby-revoked = Agora bu makinenin kaldırıldığını söyledi, bu yüzden yedek kopyası devralınmıyor. Hiçbir şey değiştirilmedi.
cli-takeover-standby-no-copy = Bu makinenin devralınacak bir yedek kopyası yok ({ $dir } içinde). Hiçbir şey değiştirilmedi.
cli-takeover-standby-diverged = Bu makinenin yedek kopyası Agora'nın en son gönderdiğini almadı, bu yüzden devralınmıyor. Hiçbir şey değiştirilmedi.
cli-takeover-standby-broken = Bu makinenin yedek kopyası okunamadı ya da yazılamadı, bu yüzden devralınmıyor. Hiçbir şey değiştirilmedi.
cli-takeover-standby-schema = Bu makinenin yedek kopyası bu Agora'nın yazdığından farklı bir biçimde. Önce burada Agora'yı güncelleyin. Hiçbir şey değiştirilmedi.
cli-takeover-standby-other-group = Bu makinenin yedek kopyası, bu makinenin katıldığından başka bir Agora'ya ait. Hiçbir şey değiştirilmedi.
cli-takeover-standby-newer = Agora'nız için daha yeni bir adres zaten kayıtlı. Bu adresi `agora wing follow` ile izleyin. Hiçbir şey değiştirilmedi.
cli-takeover-export-newer = Bu makine zaten daha yeni bir Agora'yı izliyor: "{ $name }" (dönem { $kept }). Bu dışa aktarma daha eski (dönem { $epoch }). Yeni olanın dışa aktarmasını kullanın. Yenisi tümüyle kaybolduysa bu komutu onaylayabileceğiniz bir terminalde çalıştırın. Hiçbir şey değiştirilmedi.
cli-takeover-export-newer-warn = Dikkat: bu makine zaten daha yeni bir Agora'yı izliyor: "{ $name }" (dönem { $kept }). Bu dışa aktarma daha eski (dönem { $epoch }). Hâlâ varsa yeni olanın dışa aktarmasını kullanın. Devam ederseniz bu makine yeni Agora'yı, siz onu dışa aktarıp o dosyadan ikinci kez devralana kadar izlemez.
cli-takeover-auto-refused = Otomatik devralma başlamadı ({ $reason }). Hiçbir şey değiştirilmedi; bu makine yedek kopyasını tutmaya devam ediyor.
cli-takeover-auto-after-failed = Bu makine Agora'nızı devraldı, ancak sonraki bazı adımlar çalışmadı ({ $steps }). Burada `agora` ile başlatın ve yeni adresini `agora wing follow` ile izleyin.
cli-takeover-unlogged = Devrin şu kaydı etkinlik günlüğüne yazılamadı: { $entry }. Gerekiyorsa kendiniz not edin: Agora bu kaydı daha sonra eklemeyecek.
cli-takeover-busy = Bu makine şu anda bağlı olduğu Agora'nın adresini kaydettiği için devralma durdu. Hiçbir şey kaybolmadı; kopyalanan veriler korundu. Aynı komutu --replace ile yeniden çalıştırın.
cli-takeover-copy-left = { $dir } klasöründe yalnızca kopyalanan veriler kaldı. Daha sonra bu klasöre devralmak için komuta --replace ekleyin.
cli-takeover-standby-still-running = Yedek kopya durdurulamadı, bu yüzden devralınmadı. Hiçbir şey değiştirilmedi.
cli-takeover-standby-lag-unproven = Yedek kopyanın ne kadar geride olduğu kanıtlanamıyor: bildiği en son Agora konumu { $seconds } sn önce öğrenildi ve kopyada bu konuma göre en az { $positions } konum eksikti. Bir kişi onaylamadan yalnızca --accept-unknown-lag ile devralınır (--max-behind-positions yalnızca daha fazla eksiği olduğu bilinen bir kopyayı reddeder); ya da komutu bir terminalde çalıştırın. Hiçbir şey değiştirilmedi.
cli-takeover-standby-lag-unknown = Yedek kopyanın ne kadar geride olduğu bilinmiyor (yedek, Agora ile son temasından beri kesintisiz çalışmıyordu), bu yüzden bir kişi olmadan devralınmıyor: bir terminalde çalıştırın. Hiçbir şey değiştirilmedi.
cli-takeover-old-hub-answers = Önceki makine hâlâ kendi adresinde yanıt veriyor, bu yüzden bir kişi olmadan devralınmıyor. Gerçekten kaybolduğunu kontrol edin, sonra bir terminalde çalıştırın. Hiçbir şey değiştirilmedi.
cli-takeover-old-hub-answers-warn = Dikkat: önceki makine hâlâ kendi adresinde yanıt veriyor. Yalnızca gerçekten kaybolduysa devralın; yeni Agora'yı izleyen makineler onu geri çekilmeye zorlar.
cli-takeover-old-hub-unknown = Önceki makinenin hâlâ yanıt verip vermediği anlaşılamadı (adresi zamanında çözülmedi), bu yüzden bir kişi olmadan devralınmıyor. Hiçbir şey değiştirilmedi.
cli-takeover-old-hub-unknown-warn = Dikkat: önceki makinenin hâlâ yanıt verip vermediği anlaşılamadı (adresi zamanında çözülmedi). Yalnızca gerçekten kaybolduysa devralın.
cli-takeover-standby-unsure = Bu makinenin yedek kopyası en son "{ $state }" dedi; bu, kopyanın Agora'nın durumunu tuttuğunu göstermiyor, bu yüzden devralınmıyor. Hiçbir şey değiştirilmedi.
cli-takeover-standby-record-unreadable = Bu makinenin yerel hizmeti okunamayan bir kayıtlı Agora adresi tutuyor ({ $path }), bu yüzden birinin zaten devralıp devralmadığı anlaşılamıyor. Hiçbir şey değiştirilmedi.
cli-takeover-standby-positions = Agora ile son temasında kopyada en az { $positions } konum eksikti, izin verilen { $allowed } konumdan fazla (--max-behind-positions), bu yüzden bir kişi olmadan devralınmıyor. Hiçbir şey değiştirilmedi.
cli-takeover-standby-positions-known = Agora ile son temasında kopyada { $positions } konum eksikti, izin verilen { $allowed } konumdan fazla (--max-behind-positions), bu yüzden bir kişi olmadan devralınmıyor. Hiçbir şey değiştirilmedi.
cli-takeover-missing-database = { $dir } klasöründe devralma kaydı var ancak veritabanı eksik veya boş. Klasörü olduğu gibi bırakın. Başka bir makinenin devralıp devralmadığını kontrol edin. Devralma tamamlanmadıysa --hub-dir DIR ile yeni bir klasörde yeniden deneyin.
cli-takeover-scratch = Bu klasörde yarım kalan bir devralmanın özel anahtarları ve imzalı adresi olabilir: { $dir }. Bu klasörden başlatmayın, dosyalarını paylaşmayın. Yalnızca işlem durduysa ve klasörün o işleme ait olduğundan eminseniz silin.
cli-takeover-standby-hub-dir-used = Agora veri klasörü { $dir } kullanımda. Klasörü olduğu gibi bırakın. Devralma komutunu --hub-dir DIR ekleyerek yeniden çalıştırın. DIR yerine yeni, boş bir klasör seçin. Bu makinede bundan sonra her “agora hub” komutunda --hub-dir DIR ile aynı klasörü belirtin. Hiçbir şey değiştirilmedi.
cli-takeover-standby-role-left = Devralma tamamlandı ancak oturum açtığınızda yedek yine başlayabilir. Çıkış kodu 1, kurulumun eksik kaldığını gösterir. Devralmayı tekrarlamayın. Yeniden başlatmadan önce burada `agora hub standby disable` çalıştırın. Ardından yukarıda gösterilen başlatma komutunu kullanın.
cli-hub-user-added = { $id } kullanıcısı { $role } rolüyle eklendi. Giriş kodu: { $code } (10 dakika geçerli). Agora adresini açıp kodu girsin; yenisi için `agora hub user login { $id }` çalıştırın.
cli-hub-user-none = Henüz ekip üyesi yok. Üye eklemek için `agora hub user add AD --role member` kullanın.
cli-hub-fleet-solo = Ajanlar bu Agora'nın her makinesini ve ajanını görür: onu sizden başka kimse kullanmıyor. Kişi eklediğinizde bunları yalnızca `agora hub fleet on` çalıştırırsanız görürler.
cli-hub-fleet-solo-on = Ajanlar bu Agora'nın her makinesini ve ajanını görür: onu sizden başka kimse kullanmıyor. Anahtar açık, bu yüzden kişi eklediğinizde onların ajanları da her şeyi görür; erişimleri olmayan projelerdekileri de. `agora hub fleet off` bunu kapatır.
cli-hub-fleet-user-warning = Bu Agora'da `agora hub fleet` açık, bu yüzden bu kişinin ajanları her makineyi ve ajanı görür; erişimi olmayan projelerdekileri de. `agora hub fleet off` bunu kapatır.
cli-hub-fleet-on = Ajanlar bu Agora'nın her makinesini ve ajanını görür; kişilerinin erişimi olmayan projelerdekileri de. `agora hub fleet off` bunu kapatır.
cli-hub-fleet-off = Bu Agora'yı başka kişiler de kullandığı için ajanlar yalnızca kendi projelerinin makinelerini ve ajanlarını görür. `agora hub fleet on` her makineyi ve ajanı görmelerini sağlar.
cli-hub-remote-helpers-solo = Ajanlar bu Agora'nın diğer makinelerinden yardımcı başlatmalarını isteyebilir: Agora'yı sizden başka kimse kullanmıyor. Her başlatma yine de başlayacağı makinede imzalı onayınızı ya da orada verdiğiniz kalıcı izni gerektirir.
cli-hub-remote-helpers-on = Ajanlar bu Agora'nın diğer makinelerinden, başka kişiler de kullansa, yardımcı başlatmalarını isteyebilir. Her başlatma yine de başlayacağı makinede imzalı onay gerektirir. `agora hub remote-helpers off` bunu kapatır.
cli-hub-remote-helpers-off = Bu Agora'yı başka kişiler de kullandığı için ajanlar başka makinelerden yardımcı başlatmalarını isteyemez. `agora hub remote-helpers on` buna izin verir.
cli-hub-releases-added = Bu Agora { $version } ({ $channel }) sürümünü tutuyor: { $count } program, imzalı listesine göre denetlendi. Makineleri ona güncellenebilir.
cli-hub-releases-kept-already = Bu Agora { $version } sürümünü zaten tutuyor.
cli-hub-releases-none = Agora’nızda kayıtlı sürüm yok.
cli-hub-releases-line = { $version }  { $channel }
cli-hub-releases-removed = Bu Agora artık { $version } sürümünü tutmuyor.
cli-hub-releases-unknown = Bu Agora { $version } sürümünü tutmuyor.
cli-hub-releases-failed = Sürüm eklenemedi: { $reason }
cli-hub-releases-refused = Sürüm tutulmadı: denetimden geçmedi ({ $reason }). Hiçbir şey tutulmadı.
cli-hub-plugin-added = { $name } { $version } ({ $id }) bu Agora için kuruldu. Görmek istedikleri: { $capabilities }. Her kişi pencerede onu gösterip göstermeyeceğini ve neyi görebileceğini kendisi seçer.
cli-hub-plugin-replaced = { $name } { $version } ({ $id }), { $old } sürümünün yerine bu Agora için kuruldu. Görmek istedikleri: { $capabilities }. Eski sürüme izin veren herkese, bu sürüm daha fazlasını görmek isterse pencerede yeniden sorulur.
cli-hub-plugin-line = { $id } { $version }  { $name }  görmek istedikleri: { $capabilities }  (kuruldu: { $installed })
cli-hub-plugin-none = Kurulu eklenti yok. Kurmak için `agora hub plugin add DOSYA` kullanın.
cli-hub-plugin-removed = { $id } bu Agora'dan, her kişinin ona verdiği izinlerle birlikte kaldırıldı. Pencereler bir sonraki açılışta onu göstermez.
cli-hub-plugin-unknown = Bu Agora'da { $id } adlı bir eklenti kurulu değil. `agora hub plugin list` kurulu olanları gösterir.
cli-hub-plugin-full = Bu Agora en fazla { $limit } eklenti tutar. Önce birini kaldırın (`agora hub plugin remove ID`).
cli-hub-plugin-unreadable = { $file } okunamadı. Bu komut tek bir paket dosyası alır; `agora plugin pack KLASÖR` bir klasörden paket yapar.
cli-hub-plugin-error-too-large = Bu dosya, bir eklentinin olabileceği en büyük boyut olan 2 MB'tan büyük. Hiçbir şey kurulmadı.
cli-hub-plugin-error-format = Bu dosya bir eklenti paketi değil. Hiçbir şey kurulmadı.
cli-hub-plugin-error-newer-format = Bu eklenti paketi daha yeni bir sürüm için yapılmış. Hiçbir şey kurulmadı.
cli-hub-plugin-error-too-many = Bu paket, bir eklentinin sahip olabileceğinden fazla dosya içeriyor. Hiçbir şey kurulmadı.
cli-hub-plugin-error-path = Bu paket, içinde klasör ya da yol olan bir dosya adı içeriyor ({ $detail }). Hiçbir şey kurulmadı.
cli-hub-plugin-error-link = Bu paket bir bağlantı ya da dosya olmayan başka bir şey içeriyor ({ $detail }). Hiçbir şey kurulmadı.
cli-hub-plugin-error-type = Bu paket, bir eklentinin kullanamayacağı türde bir dosya içeriyor ({ $detail }). Hiçbir şey kurulmadı.
cli-hub-plugin-error-manifest = Paketin açıklaması (agora-plugin.json) eksik ya da "{ $detail }" noktasında hatalı. Hiçbir şey kurulmadı.
cli-hub-plugin-error-capability = Bu eklenti, Agora'nın bilmediği bir şeyi görmek istiyor ({ $detail }). Hiçbir şey kurulmadı.
cli-hub-plugin-error-unlisted = Bu paket, açıklamasında listelenmeyen bir dosya içeriyor ({ $detail }). Hiçbir şey kurulmadı.
cli-hub-plugin-error-missing = Paketin açıklamasında listelenen bir dosya eksik ({ $detail }). Hiçbir şey kurulmadı.
cli-hub-plugin-error-hash = Bu paketteki bir dosya, açıklamasında listelenen dosya değil ({ $detail }). Hiçbir şey kurulmadı.
cli-hub-plugin-error-newer = Bu eklenti Agora { $detail } ya da daha yeni bir sürüm istiyor. Hiçbir şey kurulmadı.
cli-hub-user-line = { $id }  { $name }  { $role }
cli-hub-user-unknown = { $id } adında bir ekip üyesi yok.
cli-hub-user-project =   { $project } projesinde çalışır
cli-hub-user-project-path =   { $project } projesinde çalışır ({ $path })
cli-hub-user-projects-none = Henüz hiçbir makine bu Agora'ya proje bildirmedi.
cli-hub-user-projects-line = { $name }    { $path }
cli-hub-user-projects-line-host = { $name }    { $path }    ({ $host } makinesi)
cli-hub-user-unknown-machine = { $machine } adında bir makine bu Agora'ya bağlanmadı. Erişim verebileceğiniz projeleri `agora hub user projects` listeler.
cli-hub-user-unknown-project = Bu Agora { $machine } üzerinde { $project } adında bir proje bilmiyor. Erişim verebileceğiniz projeleri `agora hub user projects` listeler.
cli-hub-user-ambiguous-project = { $project } birden fazla projeye uyuyor. Makinesi ve klasörüyle birini seçin, örneğin `agora hub user grant { $id } { $machine } { $path }`:
cli-hub-user-not-granted = { $id } kullanıcısının { $project } projesine erişimi yok.
cli-hub-code = Kayıt kodu: { $code } (10 dakika geçerli). Diğer makinede şunu çalıştırın: agora node enroll --hub wss://ADRES:PORT --ca { $ca } --code { $code } --id AD
cli-enrolled = Bu makine { $id } adıyla kaydedildi. "agora wing run" ile başlatın; Agora'ya kendiliğinden bağlanır. Kayıt yeri: { $dir }.
cli-enrolled-restart = Bu makine { $id } adıyla kaydedildi. Kayıt yeri: { $dir }. Yeni bağlantıyı kullanmak için bu makinede önce `agora down`, ardından `agora` çalıştırın.
cli-record-stays = Bu Agora bundan sonra olanları görür. Önceki etkinlik kaydı bu makinede kalır: { $path }
cli-enroll-not-saved = Agora bu makineyi kabul etti, ama sonuç burada kaydedilemedi: { $reason }. Kod kullanıldı. Bunu giderip yeni bir kod isteyin.
cli-enroll-refused = Agora bu makineyi kaydetmeyi reddetti ({ $code }). Kod yanlış, süresi dolmuş veya zaten kullanılmış olabilir.
cli-enroll-ca-wrong = Sertifika dosyası { $address } adresindeki Agora'ya ait değil: bozuk ya da başka bir dosya. Agora'nızın çalıştığı makinede `agora hub ca path` doğru dosyanın yerini söyler: onu buraya kopyalayıp yeniden kaydedin. Hiçbir şey kaydedilmedi.
cli-enroll-unreachable = { $address } adresindeki Agora'nıza ulaşılamadı ({ $reason }). Çalışıyor mu, adres doğru mu? Hiçbir şey kaydedilmedi.
cli-enroll-kept-off = { $address } adresindeki Agora'nıza ulaşılamadı: macOS "{ $reason }" diye cevap verdi. Agora'nız çalışıyorsa bu Mac, `agora`nın yerel ağa ulaşmasına izin vermemiş: Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da `agora`ya izin verin, sonra komutu yeniden çalıştırın. Hiçbir şey kaydedilmedi.
cli-enroll-answer-invalid = Agora bu makinenin kullanamayacağı bir sertifikayla yanıt verdi ({ $what }); hiçbir şey saklanmadı. CA dosyasının Agora'nın kendisine ait olduğunu (Agora'da `agora hub fingerprint`) ve bu makinenin saatinin doğru olduğunu denetleyip yeniden kaydedin.
cli-hub-notify-added = { $file } dosyasına eklendi. Kullanmak için Agora'yı yeniden başlatın.
cli-hub-notify-none = Henüz bildirim hedefi yok. --ntfy URL ya da --webhook URL ile ekleyin ({ $file }).
cli-hub-notify-bad-url = Bu bir http:// ya da https:// adresi değil.
cli-hub-notify-sent = { $target } hedefine deneme mesajı gönderildi.
cli-hub-notify-refused = { $target }, { $status } durum koduyla yanıt verdi.
cli-hub-notify-unreachable = { $target } hedefine ulaşılamadı: { $reason }
cli-hub-prices-updated = Fiyat tablosu güncellendi: { $count } model.
cli-hub-prices-failed = Fiyat tablosu güncellenemedi: { $reason }
cli-hub-prices-skipped = prices.json içindeki { $count } kayıt anlaşılamadı ve yok sayılıyor. Her kayıtta giriş ve çıkış fiyatı (milyon token başına USD) olmalı.
cli-hub-prices-auto-running = Agora fiyat tablosunu { $url } adresinden kendisi, yaklaşık günde bir alıyor ("agora hub prices auto off" durdurur).
cli-hub-prices-bad-url = Bu bir http:// veya https:// adresi değil.
cli-hub-prices-status = Fiyat kataloğunun sunucusu { $status } durumuyla yanıt verdi, hiçbir şey değişmedi. Yönlendirme izlenmez: son adresi --url ile verin.
cli-hub-prices-not-catalog = Yanıt bir fiyat kataloğu değil (ya da çok büyük), hiçbir şey değişmedi.
cli-hub-prices-shrunk = Katalogda yalnızca { $count } modelin fiyatı var, kullanılan tablonun yarısından az (en az { $floor } gerekir), bu yüzden kullanılmadı.
cli-hub-prices-store-failed = Agora'nın klasörüne yazılamadı: { $reason }
cli-hub-prices-set = Agora artık { $model } modelini sizin fiyatınızla hesaplıyor. Çalışan bir Agora bunu birkaç saniye içinde kullanır.
cli-hub-prices-unset = { $model } için fiyatınız kaldırıldı; yeniden kataloğun fiyatı geçerli. Çalışan bir Agora bunu birkaç saniye içinde kullanır.
cli-hub-prices-no-override = { $model } için sizin bir fiyatınız yok.
cli-hub-prices-bad-model = Model adı boşluksuz, 1 ile 128 karakter arasında olmalı; örneğin anthropic/claude-sonnet-4-5.
cli-hub-prices-bad-price = Fiyat, milyon token başına ABD doları cinsinden 0 ile 1000000 arasında bir sayıdır.
cli-hub-prices-too-many = Fiyat listenizde { $count } model var ve sınır doldu. Birini "agora hub prices unset MODEL" ile kaldırın.
cli-hub-prices-overrides-unreadable = { $file } bu komutun değiştirebileceği bir fiyat listesi değil, olduğu gibi bırakıldı. Düzeltin ya da silin, sonra yeniden deneyin.
cli-hub-prices-auto-on = Agora fiyat tablosunu { $url } adresinden kendisi, yaklaşık günde bir alacak; tablosu bir günden eskiyse birkaç dakika içinde başlar. Çalışan bir Agora birkaç saniye içinde başlar.
cli-hub-prices-auto-off = Agora fiyat tablosunu artık kendisi almıyor. "agora hub prices update" istediğinizde bir kez alır.
cli-hub-prices-show-bundled = Fiyatlar: bu sürümle gelen tablo ({ $count } model).
cli-hub-prices-show-refreshed = Fiyatlar: { $at } tarihinde alınan tablo ({ $count } model).
cli-hub-prices-show-auto-off = Kendiliğinden alma: kapalı ("agora hub prices auto on" açar).
cli-hub-prices-show-auto-on = Kendiliğinden alma: açık, { $url } adresinden, yaklaşık günde bir.
cli-hub-prices-show-last-ok = Son alma: { $at }, tamam.
cli-hub-prices-show-last-failed = Son alma: { $at }, başarısız ({ $code }); daha sonra yeniden denenir.
cli-hub-prices-show-no-overrides = Sizin fiyatlarınız: yok.
cli-hub-prices-show-override = { $model } için fiyatınız: giriş { $input }, çıkış { $output }, önbellek okuma { $cache_read }, önbellek yazma { $cache_write } (milyon token başına USD).
cli-hub-prices-show-override-bad = { $model } için fiyatınız anlaşılamadı ve yok sayılıyor (giriş ve çıkış gerekir).
cli-hub-themes-on = Tema kataloğu açık: bu Agora'ya giriş yapan herkes tema düzenleyicide katalogdaki temalara göz atıp kurabilir. `agora hub themes off` onu yeniden gizler.
cli-hub-themes-off = Tema kataloğu kapalı: pencereler katalog göstermez. `agora hub themes on` bu Agora'ya giriş yapan herkesin katalogdaki temalara göz atıp kurmasını sağlar.
cli-hub-themes-never-updated = Henüz bir şey getirilmedi. `agora hub themes update --url URL` kataloğun dizinini getirir (projenin katalog deposu henüz yok, bu yüzden adresini verin).
cli-hub-themes-updated-at = { $count } tema, { $when } tarihinde { $url } adresinden getirildi.
cli-hub-themes-no-url = Henüz katalog adresi yok. Kataloğun index.json adresini `--url` ile verin (projenin katalog deposu henüz yok); sonraki güncellemeler onu yeniden kullanır.
cli-hub-themes-updated = Tema kataloğu güncellendi: { $kept } tema tutuldu, { $refused } reddedildi.
cli-hub-themes-still-off = Katalog kapalı, bu yüzden pencereler onu henüz göstermez. `agora hub themes on` onu açar.
cli-hub-themes-refused = { $id } reddedildi: { $reason }
cli-hub-themes-problem = {"  "}{ $text }
cli-hub-themes-failed = Tema kataloğu güncellenemedi: { $reason } Hiçbir şey değişmedi.
cli-hub-themes-theme-unreachable = { $id } dosyası getirilemedi: { $reason }
cli-hub-themes-index-address = adres https:// değil (düz http:// yalnızca bu makineye izinli).
cli-hub-themes-index-fetch = ona ulaşılamadı.
cli-hub-themes-index-timeout = yanıt vermesi çok uzun sürdü.
cli-hub-themes-index-status = { $status } durumuyla yanıt verdi (yönlendirme izlenmez: son adresi verin).
cli-hub-themes-index-too-large = { $max } KiB'tan büyük.
cli-hub-themes-index-json = JSON değil.
cli-hub-themes-index-format = bir tema kataloğu dizini değil ("agora-theme-catalog": 1 ve bir "themes" listesi gerekir).
cli-hub-themes-index-newer = bu Agora sürümünün okuduğundan daha yeni bir biçimde. Agora'yı güncelleyin.
cli-hub-themes-index-unknown-field = bu sürümün bilmediği bir alanı var: { $field }.
cli-hub-themes-index-too-many = { $max } temadan fazlasını listeliyor.
cli-hub-themes-refused-entry = dizindeki girdisinde geçerli bir { $field } yok.
cli-hub-themes-refused-unknown-field = dizindeki girdisinde bu sürümün bilmediği bir alan var: { $field }.
cli-hub-themes-refused-duplicate = dizindeki başka bir temanın kimliği aynı.
cli-hub-themes-refused-status = dosyası { $status } durumuyla yanıt verdi (yönlendirme izlenmez).
cli-hub-themes-refused-too-large = dosyası { $max } KiB'tan büyük.
cli-hub-themes-refused-total = kataloğun temaları birlikte { $max } KiB'tan büyük olurdu.
cli-hub-themes-refused-hash = dosyası, dizinin verdiği SHA-256 değerine sahip değil.
cli-hub-themes-refused-not-text = dosyası UTF-8 metin değil.
cli-hub-themes-refused-theme = Agora'nın kullanabileceği bir tema değil:
cli-hub-plugins-on = Eklenti kataloğu açık: pencereler eklentilerini kullanılabilir olarak listeler; onları bu makinede `agora hub plugins install ID` ile kurabilirsiniz. `agora hub plugins off` onu yeniden gizler.
cli-hub-plugins-off = Eklenti kataloğu kapalı: pencereler katalog göstermez ve ondan hiçbir şey kurulmaz. `agora hub plugins on` onu açar.
cli-hub-plugins-key-is = Katalog anahtarı: { $fingerprint }. Her dizin, içindeki bir öğe kullanılmadan önce bu anahtarla doğrulanır.
cli-hub-plugins-no-key = Katalog anahtarı ayarlanmamış, bu yüzden katalog kullanılamaz. Kataloğun yayımladığı anahtarı `agora hub plugins key set FILE` ile ayarlayın (.pub dosyası; parmak izini projenin yayımladığıyla karşılaştırın).
cli-hub-plugins-key-set = Katalog anahtarı ayarlandı: { $fingerprint }. Onu projenin yayımladığı parmak iziyle karşılaştırın. Başka bir anahtarın yerini aldıysa eskisiyle getirilen katalog unutuldu: `agora hub plugins update` komutunu yeniden çalıştırın.
cli-hub-plugins-key-private = Bu bir özel anahtar. Açık anahtarı (.pub dosyasını) verin; hiçbir şey tutulmadı.
cli-hub-plugins-key-invalid = Bu tek bir ssh-ed25519 açık anahtarı (bir `ssh-ed25519 AAAA…` satırı ya da onu taşıyan bir allowed-signers satırı) değil. Hiçbir şey tutulmadı.
cli-hub-plugins-key-unreadable = { $file } okunamadı.
cli-hub-plugins-never-updated = Henüz bir şey getirilmedi. `agora hub plugins update --url URL` kataloğun dizinini getirir (projenin katalog deposu henüz yok, bu yüzden adresini verin).
cli-hub-plugins-updated-at = { $count } eklenti (dizin seri numarası { $serial }), { $when } tarihinde { $url } adresinden getirildi.
cli-hub-plugins-no-url = Henüz katalog adresi yok. Kataloğun index.json adresini `--url` ile verin (projenin katalog deposu henüz yok); sonraki güncellemeler onu yeniden kullanır.
cli-hub-plugins-updated = Eklenti kataloğu güncellendi: { $kept } eklenti tutuldu, { $refused } reddedildi (dizin seri numarası { $serial }). Hiçbir şey kurulmadı ya da yükseltilmedi.
cli-hub-plugins-newer = Katalogda { $id } için daha yeni bir sürüm var: { $old } → { $new }. `agora hub plugins upgrade { $id }` neyin değiştiğini gösterir ve yükseltmeden önce sorar.
cli-hub-plugins-still-off = Katalog kapalı, bu yüzden pencereler onu listelemez ve ondan hiçbir şey kurulmaz. `agora hub plugins on` onu açar.
cli-hub-plugins-failed = Eklenti kataloğu güncellenemedi: { $reason } Hiçbir şey değiştirilmedi.
cli-hub-plugins-refused = { $id } reddedildi: { $reason }
cli-hub-plugins-refused-field = dizindeki girdisinde geçerli bir { $field } yok.
cli-hub-plugins-refused-unknown-field = dizindeki girdisinde bu sürümün bilmediği bir alan var: { $field }.
cli-hub-plugins-refused-duplicate = dizindeki başka bir eklentinin kimliği aynı.
cli-hub-plugins-shot-refused = { $id } eklentisinin { $number }. ekran görüntüsü saklanmadı ({ $reason ->
    [fetch] indirilemedi
    [size] boyutu dizinin verdiği boyut değil ya da çok büyük
    [hash] SHA-256 değeri dizinin verdiği değer değil
    [kind] adının söylediği türde bir PNG ya da WebP görseli değil
   *[pixels] 2560 × 1600 pikselden büyük
}); eklenti saklandı.
cli-hub-plugins-index = dizin: { $reason }
cli-hub-plugins-signature-fetch = dizinin imzası (index.json.sig): { $reason }
cli-hub-plugins-fetch-address = kullanılabilir bir adresi yok: https:// olmalı (düz http:// yalnızca bu makineye).
cli-hub-plugins-fetch-fetch = ulaşılamadı.
cli-hub-plugins-fetch-timeout = yanıt vermesi çok uzun sürdü.
cli-hub-plugins-fetch-status = { $status } durum koduyla yanıt verdi (yönlendirme izlenmez: son adresi verin).
cli-hub-plugins-fetch-too-large = { $max } KiB'tan büyük.
cli-hub-plugins-index-json = JSON değil.
cli-hub-plugins-index-format = bir eklenti kataloğu dizini değil ("agora-plugin-catalog": 1, bir "serial" ve bir "plugins" listesi gerekir).
cli-hub-plugins-index-newer = Agora'nın bu sürümünün okuduğundan daha yeni bir biçimde. Agora'yı güncelleyin.
cli-hub-plugins-index-unknown-field = bu sürümün bilmediği bir alan içeriyor: { $field }.
cli-hub-plugins-index-too-many = { $max } eklentiden fazlasını listeliyor.
cli-hub-plugins-signature-malformed = dizinin imzası bu sürümün okuduğu bir SSH imzası değil.
cli-hub-plugins-signature-wrong-key = dizin, bu Agora'da ayarlı katalog anahtarından başka bir anahtarla imzalanmış.
cli-hub-plugins-signature-namespace = dizinin imzası eklenti kataloğu için değil, başka bir kullanım için yapılmış.
cli-hub-plugins-signature-invalid = dizinin imzası ona uymuyor: dizin ya da imzası imzalandıktan sonra değiştirilmiş.
cli-hub-plugins-rollback = dizin, bu Agora'nın son aldığından (seri { $seen }) daha eski (seri { $offered }); o zamandan beri geri çekilmiş sürümleri adlandırıyor olabilir.
cli-hub-plugins-serial-reused = dizin, bu Agora'nın son aldığı dizinin serisini (seri { $serial }) taşıyor ama içeriği başka: imzalı bir dizin yeni bir seri olmadan asla değiştirilmez.
cli-hub-plugins-not-installed = Hiçbir şey kurulmadı: { $reason }
cli-hub-plugins-line = {"  "}{ $text }
cli-hub-plugins-install-asks = { $id } eklentisinin görmek istedikleri: { $capabilities }
cli-hub-plugins-install-what = { $name } { $version }, yapan { $author }, lisans { $licence }, eklenti kataloğundan; paketi imzalı dizindeki kayıtla karşılaştırıldı.
cli-hub-plugins-upgrade-asks = { $id } için görmek istedikleri değişiyor:
cli-hub-plugins-caps-added = daha fazlasını görmek istiyor: { $capabilities }
cli-hub-plugins-caps-removed = artık istemiyor: { $capabilities }
cli-hub-plugins-caps-same = yeni bir şey istemiyor
cli-hub-plugins-caps-kept = hâlâ istiyor: { $capabilities }
cli-hub-plugins-upgrade-version = { $name } { $old } → { $new }, yapan { $author }, lisans { $licence }; paketi imzalı dizindeki kayıtla karşılaştırıldı.
cli-hub-plugins-confirm = Bu Agora'ya kurulsun mu? [e/H]
cli-hub-plugins-needs-yes = Hiçbir şey kurulmadı: sorulacak bir terminal yok. Yukarıdakileri okuduktan sonra --yes ekleyin.
cli-hub-plugins-declined = Hiçbir şey kurulmadı.
cli-hub-plugins-installed = { $name } { $version } ({ $id }) katalogdan kuruldu. Her kişi pencerede onu gösterip göstermeyeceğini ve neyi görebileceğini kendisi seçer.
cli-hub-plugins-upgraded = { $name } ({ $id }) { $version } sürümüne yükseltildi. Eski sürüme izin veren herkese, bu sürüm daha fazlasını görmek isterse pencerede yeniden sorulur.
cli-hub-plugins-install-off = eklenti kataloğu kapalı. `agora hub plugins on` onu açar.
cli-hub-plugins-install-not-verified = katalog şu anki anahtarla getirilmedi. Önce `agora hub plugins update` çalıştırın.
cli-hub-plugins-install-not-in-catalog = katalogda { $id } adlı bir eklenti yok. `agora hub plugins update` en yeni dizinini getirir.
cli-hub-plugins-install-installed = { $id } { $version } zaten kurulu. `agora hub plugins upgrade { $id }` daha yeni bir sürümü alır.
cli-hub-plugins-install-not-installed = { $id } kurulu değil. `agora hub plugins install { $id }` onu kurar.
cli-hub-plugins-install-not-newer = katalogdaki { $id } ({ $offered }), kurulu olandan ({ $installed }) daha yeni değil.
cli-hub-plugins-install-fetch = paketi: { $reason }
cli-hub-plugins-install-size = paketi imzalı dizinin verdiği boyutta değil.
cli-hub-plugins-install-hash = paketi imzalı dizinin verdiği SHA-256'ya sahip değil: paket, dizin imzalandıktan sonra değiştirilmiş.
cli-hub-plugins-install-mismatch = paket tanımındaki { $field } değeri, imzalı dizindekiyle uyuşmuyor.
cli-hub-plugins-install-changed = siz yanıtlarken katalog ya da bu Agora'da kurulu eklentiler değişti. Şimdi neyi kuracağını görmek için komutu yeniden çalıştırın.
cli-hub-ssh-started = { $file } dosyasındaki { $count } makineye SSH tünelleri açık tutuluyor.
cli-hub-ssh-skipped = { $file } dosyasının { $count } satırı anlaşılamadı ve yok sayılıyor. Her satır `AD HEDEF [PORT]` olmalı.
cli-hub-ssh-none = Henüz SSH makinesi yok. "agora hub ssh add AD HEDEF" ile ekleyin.
cli-hub-ssh-down-log = { $name }: { $why }
cli-hub-ssh-down = { $cause ->
        [port_held] kapalı: o makinedeki { $port } portu hâlâ dolu; büyük olasılıkla kopan önceki bağlantı tutuyor ya da SSH sunucusu port yönlendirmeye izin vermiyor. { $seconds } sn sonra yeniden denenecek. Önceki bağlantı zamanla kendiliğinden kapanır; sshd_config dosyasındaki ClientAliveInterval 15 ve ClientAliveCountMax 3 bunu bir dakikaya indirir.
        [signin_refused] kapalı: makine SSH anahtarınızla girişi reddetti. { $seconds } sn sonra yeniden denenecek.
        [host_key] kapalı: makinenin SSH anahtarı known_hosts dosyanızda yok ya da değişmiş. Bir kez kendiniz ssh ile bağlanıp anahtarı denetleyin. { $seconds } sn sonra yeniden denenecek.
        [unreachable] kapalı: makineye ulaşılamıyor. { $seconds } sn sonra yeniden denenecek.
       *[other] kapalı: ssh sonlandı. { $seconds } sn sonra yeniden denenecek. Nedenini görmek için aynı hedefe kendiniz ssh ile bağlanmayı deneyin.
    }
cli-hub-ssh-unguarded = { $why ->
        [account] { $name }: SSH hesabı komut çalıştırmıyor, bu yüzden kopan bir bağlantı oradaki portu kendiliğinden boşaltamaz. Tünel önceki gibi çalışır. O makinenin sshd_config dosyasındaki ClientAliveInterval 15 ve ClientAliveCountMax 3 aynı işi görür.
        [settings] { $name }: SSH ayarlarınız bu makine için tek bağlantıyı oturumlar arasında paylaşıyor ya da kendi komutunu veriyor, bu yüzden Agora o bağlantıya dokunmuyor. Tünel önceki gibi çalışır, ama kopan bir bağlantı oradaki portu bir süre tutabilir.
       *[unknown] { $name }: ssh, bu makine için ayarlarınızı bildirmedi (aynı hedefle ssh -G komutunu deneyin). Tünel önceki gibi çalışır, ama kopan bir bağlantı oradaki portu bir süre tutabilir.
    }
cli-hub-ssh-bad = Bu makine eklenemez. Ad yalnızca harf, rakam, ".", "_" veya "-" içerebilir ve daha önce kullanılmamış olmalıdır; hedef "-" ile başlayamaz ve boşluk içeremez.
cli-hub-ssh-added = { $name } makinesi { $file } dosyasına eklendi. Tünelini açmak için Agora'yı yeniden başlatın (makinenin sunucu anahtarı known_hosts dosyanızda olmalı). Sonra Agora'nın CA sertifikasını ({ $ca }) { $name } makinesine kopyalayıp orada şunu çalıştırın: agora node enroll --hub wss://localhost:{ $port } --ca CA_DOSYASI --code { $code } --id { $name }   (kod 10 dakika geçerli), ardından: agora node run --project YOL
cli-hub-ssh-unknown = { $name } adında bir SSH makinesi yok. Önce "agora hub ssh add AD HEDEF" ile ekleyin.
cli-hub-ssh-install-plan = { $name } ({ $destination }) makinesine yerel hizmet kurulacak: sürüm { $version }, kaynak { $base }. Adımlar: Mevcut kurulum denetlenecek, program dosyası indirilip doğrulanacak, tünel üzerinden kaydedilecek ve kullanıcı hizmeti olarak çalıştırılacak. Yönetici yetkisi gerekmez. Devam edilsin mi? [e/H]
cli-hub-ssh-install-key-unreadable = { $path } konumundaki sürüm anahtarı okunamadı.
cli-hub-ssh-install-unsigned-hint = Sabitlenmiş anahtar yoksa resmî sürümleri yerleşik sürüm anahtarıyla doğrulamak için --unsigned seçeneğini kullanmayın.
cli-hub-ssh-install-cancelled = Hiçbir şey değiştirilmedi.
cli-hub-ssh-install-check = 1/4 Makine denetleniyor…
cli-hub-ssh-install-binary = 2/4 Yayınlanan program dosyası indiriliyor ve doğrulanıyor…
cli-hub-ssh-install-enroll = 3/4 Yerel hizmet kaydediliyor (tünel açık olmalı: Agora çalışıyor olmalı)…
cli-hub-ssh-install-run = 4/4 Yerel hizmet başlatılıyor…
cli-hub-ssh-install-done = Bitti: { $name } kaydedildi ve yerel hizmeti { $service } kullanıcı hizmeti olarak çalışıyor. Orada onay verebilmek için yine de { $name } üzerinde bir cihaza güvenmeniz gerekir ("agora node trust").
cli-hub-ssh-install-manual = { $name } kaydedildi ama kullanıcı hizmetleri için ne systemd ne de launchd var. Yerel hizmeti orada kendiniz başlatın, örneğin: { $command }
cli-hub-ssh-install-failed = { $name } üzerinde "{ $step }" adımında durdu: { $detail } Önceden yapılanlar: { $done }. Hiçbir şey geri alınmadı.
cli-hub-ssh-install-release = indirilen sürüm
cli-update-current = Agora { $version } en yeni sürüm.
cli-update-available = Agora { $version } hazır (şu an { $current } kullanılıyor). Kurmak için "agora update" çalıştırın.
cli-update-local-network = macOS, Agora'nın yerel ağı kullanıp kullanamayacağını yeniden sorabilir: izin verin (ya da Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da `agora`yı açın), sonra yerel hizmeti bir kez daha yeniden başlatın. Çalışmakta olan yerel hizmet, izin verdikten sonra yeniden başlatılana kadar başka bir makinedeki Agora'ya ulaşamaz; bağlı olup olmadığını `agora status` söyler.
cli-update-namespaces-profile-moved = Kısıtlı ajanlar artık kendi ad alanlarını almıyor: onlara bunları veren AppArmor profili { $named } programını adlandırıyor, ama bu program { $program }. Root adımını yeniden çalıştırın, sonra yerel hizmeti yeniden başlatın: `{ $command }`
cli-update-namespaces-profile-copy = Kısıtlı ajanlar artık kendi ad alanlarını almıyor: onlara bunları veren AppArmor profili { $named } programını adlandırıyor, ama bu program { $program } ve size ait, bu yüzden hiçbir profil onu adlandıramaz. Bu sürümü profilin adlandırdığı, root'a ait yola koyun, sonra yerel hizmeti o programla çalıştırın (oturum açma hizmeti için `{ $named } service install`) ve yeniden başlatın: `{ $command }`
cli-root-update-usage = Programın root kullanıcısına ait kopyasıyla `root-step setup UID MUTLAK-BAŞLANGIÇ-KLASÖRÜ [stable|preview]`, `root-step verify` veya `root-step repair MUTLAK-BAŞLANGIÇ-KLASÖRÜ` komutlarından birini çalıştırın.
cli-root-update-program = Bu komut için /usr/libexec/agora-step dizinindeki root kullanıcısına ait Agora programını kullanın.
cli-root-update-setup-complete = Linux root güncelleyicisi hazır.
cli-root-update-repaired = Kurulu ve doğrulanmış { $version } sürümü kaydedildi.
cli-root-update-current = Programın root kullanıcısına ait kopyasında { $version } sürümü zaten kurulu.
cli-root-update-would-install = Güncelleme uygulanırsa { $version } sürümü kurulacak.
cli-root-update-would-restart = { $version } sürümü kurulu. Oturum hizmetlerinin yeniden başlatılması gerekiyor.
cli-root-update-refused = Root güncelleyicisi isteği tamamlayamadı ({ $code }).
cli-root-update-queued = { $version } sürümü root güncelleyicisinin kuyruğuna eklendi. İlerlemeyi görmek için `agora doctor` komutunu çalıştırın.
cli-root-update-stuck = { $version } sürümü root güncelleyicisinin kuyruğunda, ancak izleyicisi durmuş; bu yüzden henüz kurulmuyor. Bir yönetici güncelleyiciyi `sudo systemctl start agora-root-step.service` komutuyla şimdi başlatabilir. Ardından agora doctor çalıştırın.
cli-root-update-inbox-unwritable = Root güncelleyicisinin gelen kutusuna erişilemiyor (root_update.inbox_unwritable).
cli-root-update-submit-failed = İmzalı sürüm root güncelleyicisinin kuyruğuna eklenemedi.
cli-root-update-other-folder = Root güncelleyicisine iletilmedi: bu makinenin oturum açma hizmetleri { $folder } Agora klasörünü çalıştırıyor, bu güncelleme ise { $home } için çalıştı. Sürümü onun kurması için agora update komutunu { $folder } için yeniden çalıştırın (AGORA_HOME olmadan ya da o klasöre ayarlıyken); ya da aşağıdaki adımı uygulayın.
cli-root-update-folder-unknown = Root güncelleyicisine iletilmedi: bu makinenin oturum açma hizmetlerinin çalıştırdığı Agora klasörü kayıtlarından okunamıyor. Onları agora service install ile yeniden kurun, sonra agora update komutunu yeniden çalıştırın; ya da aşağıdaki adımı uygulayın.
doctor-root-update-current = Linux root güncelleyicisinin kurduğu son sürüm { $detail }.
doctor-root-update-applying = Linux root güncelleyicisi { $detail } sürümünü kuruyor.
doctor-root-update-applying-stopped = Linux root güncelleyicisi { $detail } sürümünü kurmayı bitiremeden durdu. Yeniden kuyruğa eklemek için agora update --version { $detail } komutunu çalıştırın.
doctor-root-update-applying-stopped-waiting = Linux root güncelleyicisi { $detail } sürümünü kurmayı bitiremeden durdu ve gönderimi hâlâ bekliyor; bu yüzden agora update yenisini kuyruğa ekleyemez. Bir yönetici güncelleyiciyi sudo systemctl start agora-root-step.service komutuyla yeniden başlatabilir ya da makine yeniden başlatılabilir; güncelleyici o zaman bekleyen gönderimi işler.
doctor-root-update-restart-pending = { $detail } sürümü kuruldu. Oturum hizmetlerinin yeniden başlatılması bekleniyor.
doctor-root-update-marker-blocked = Root güncelleyicisi güncelleme işaretini alamadı ({ $detail }). Gelen kutusunu kontrol edip yeniden deneyin.
doctor-root-update-blocked = Root güncelleyicisi sürümü kuramadı ({ $detail }).
doctor-root-update-inbox = Bu hesapla root güncelleyicisinin gelen kutusuna erişilemiyor ({ $detail }). Yönetici olarak yapılması gereken adımı elle uygulayın.
doctor-root-update-status = Linux root güncelleyicisinin durumu okunamadı ({ $detail }).
cli-root-update-watcher-inactive = Root güncelleyicisi duraklatılmış ya da izleyicisi çalışmıyor (root_update.watcher_inactive); bu yüzden bu sürüm kuyruğa eklenmedi. Bir yönetici izleyiciyi `sudo systemctl start agora-root-step.path` komutuyla başlatabilir; ardından agora update komutunu yeniden çalıştırın. İzleyici başlamazsa agora doctor çalıştırın.
doctor-root-update-stuck = Linux root güncelleyicisini bekleyen bir sürüm var, ancak izleyicisi durmuş ({ $detail }); bu yüzden kurulmuyor. Bir yönetici güncelleyiciyi sudo systemctl start agora-root-step.service, ardından izleyiciyi sudo systemctl start agora-root-step.path komutuyla başlatabilir. İzleyici yine “Too many open files” hatasıyla durursa sistemde root için dosya izleyicisi kalmamıştır (fs.inotify.max_user_instances).
doctor-root-update-watcher = Root güncelleyicisinin izleyicisi çalışmıyor ({ $detail }); bu yüzden sonraki sürüm kendiliğinden kurulmaz. Bir yönetici izleyiciyi sudo systemctl start agora-root-step.path komutuyla başlatabilir. Yine “Too many open files” hatasıyla durursa sistemde root için dosya izleyicisi kalmamıştır (fs.inotify.max_user_instances).
doctor-root-update-service-folder = Oturum açma hizmetlerinin çalıştırdığı Agora klasörü kayıtlarından okunamıyor ({ $detail }), bu yüzden agora update sürümleri root güncelleyicisine iletmiyor. Onları agora service install ile yeniden kurun.
doctor-host-events-unknown = Son bir saatte buradaki host kipindeki ajanlar Agora'nın bilmediği { $count } olay adı bildirdi, her ajan çalışması için bir kez sayıldı (en yenisi: { $detail }); hiçbiri bir şey değiştirmedi. Ajanın daha yeni bir sürümü, Agora'nın bu sürümünün henüz bilmediği adlar kullanıyor olabilir.
doctor-host-protocol = { $mode ->
    [host] { $detail } host kipinde çalışıyor: programı kendi durumunu bildiriyor ve uyandırmayı bir bildirim olarak alıyor (protokol { $protocol }; araç { $version } diyor).{ $standby ->
        [true] { " " }Bu araç, uyandırıldığında yeni bir tur başlatmayı desteklediğini bildiriyor.
       *[false] { "" }
    }
   *[screen] { $detail } ekran kurallarıyla izleniyor ve terminaline yazılan bildirimle uyandırılıyor: programı { $why ->
        [missing] bulunamadı
        [failed] host denetiminden başarıyla geçemedi ya da süresinde yanıt vermedi
        [too_long] host denetimine fazla uzun bir yanıt verdi
        [not_json] host denetimine beklenen biçimde yanıt vermedi
        [no_version] bir host protokol sürümü söylemiyor (eski bir sürüm)
       *[no_common_version] bu Agora'nın konuştuğu bir host protokol sürümü konuşmuyor
    }.
}
doctor-second-name-stale = Bu programın yanındaki { $detail } bu program değil (yenilenmemiş eski bir sürüm kopyası ya da başka bir program); agora aynı şekilde çalışır. Eski bir Agora'nınsa silin ve kurulum betiğini yeniden çalıştırın.
doctor-release-host = { $why ->
    [flag] Sürümler { $detail } adresinde aranır (--release-url ile belirlendi).
    [env] Sürümler { $detail } adresinde aranır (AGORA_RELEASE_URL değişkeniyle belirlendi).
    [file] Sürümler { $detail } adresinde aranır (veri klasöründeki release-url dosyasında belirlendi).
   *[default] Sürümler { $detail } adreslerinde aranır; en yeni sürümü bildiren adres kullanılır.
}
doctor-release-host-http = { $detail } sürüm adresi https değil: sunduğu her şey yine sürüm anahtarıyla denetlenir, ancak yoldaki herkes bu makinenin sürüm sorduğunu görebilir ya da sürüm almasını engelleyebilir.
cli-root-update-busy = Root güncelleyicisi bir güncelleme isteğini işliyor. Bu sürümü yeniden göndermeden önce işlemin bitmesini bekleyin.
cli-update-root-step = Bir adım kaldı: bunu yönetici olarak çalıştırın: `{ $command }`
cli-update-root-step-restart = Sonra yerel hizmeti yeniden başlatın: `{ $command }`
cli-update-root-step-done = Yerel hizmetin çalıştırdığı kopya zaten bu sürümde. Kullanmak için yerel hizmeti yeniden başlatın: `{ $command }`
cli-update-desktop-app = Bu makinedeki Agora uygulaması ({ $app }) ayrı güncellenir. { $version } sürümünden eskiyse { $version } sürümünü şu kurulum dosyasıyla kurun: { $url } (.sha256 ve .sig dosyaları yanında). `agora update` orada kendisi bir şey kurmaz.
cli-update-desktop-app-older = Bu makinedeki Agora uygulaması ({ $app }) { $have } sürümünde ve ayrı güncellenir. { $version } sürümünü şu kurulum dosyasıyla kurun: { $url } (.sha256 ve .sig dosyaları yanında). `agora update` orada kendisi bir şey kurmaz.
cli-update-manifest-older = Manifestler klasöründe { $file } var: { $kind } için değiştirilmiş daha eski bir tanım (sürüm { $from }; yeni programda { $shipped } yerleşik) ve hâlâ yerleşik olanın yerine geçiyor. Bilerek değiştirmediyseniz `agora manifests set-aside { $kind }` çalıştırın.
cli-manifests-older = { $file }, yerleşik { $kind } tanımının yerine daha eski bir tanım koyuyor (sürüm { $from }; bu programda { $shipped }). `agora manifests set-aside { $kind }` dosyanın adını değiştirir ve yerleşik tanım kullanılır.
cli-manifests-older-none = Manifestler klasöründe hiçbir dosya yerleşik bir ajan tanımının yerine daha eski bir tanım koymuyor.
cli-manifests-set-aside = { $file } artık { $aside } adını taşıyor ve okunmuyor; { $kind } için yerleşik tanım ({ $shipped }) kullanılıyor. Hiçbir şey silinmedi: yeniden kullanmak için eski adını geri verin.
cli-manifests-set-aside-none = Manifestler klasöründe { $kind } için yerleşik olanın yerine geçen daha eski bir tanım yok; hiçbir dosyanın adı değişmedi.
cli-manifests-set-aside-failed = { $file } yeniden adlandırılamadı ({ $reason }); hiçbir şey değişmedi.
cli-update-done = Agora { $version } sürümüne güncellendi. Çalışan ajanlar çalışmaya devam eder; yeni sürümü kullanmak için yerel hizmeti yeniden başlatın (agora down, sonra agora; ya da oturum açma hizmetini yeniden başlatın).
cli-update-second-name-made = { $file } oluşturuldu: `wing` bu programın ikinci adıdır, yani `wing run` ile `agora wing run` aynıdır.
cli-update-second-name-not-made = İkinci ad `wing`, agora'nın yanında oluşturulamadı; agora aynı şekilde çalışır.
cli-update-second-name-not-renewed = { $file } güncellemeyle yenilenemedi; agora aynı şekilde çalışır. Yeniden oluşturmak için silin ve kurulum betiğini çalıştırın.
cli-update-second-name-stale = { $file } bu program değil (yenilenmemiş eski bir sürüm kopyası ya da başka bir program), bu yüzden güncelleme onu olduğu gibi bıraktı; agora aynı şekilde çalışır. Eski bir Agora'nınsa silin ve kurulum betiğini yeniden çalıştırın.
cli-update-hub-kept = Bu makine Agora'nızı çalıştırıyor, bu yüzden { $version } sürümünü diğer makineleriniz için de tutuyor: { $count } program, bu diskte { $megabytes } MB, imzalı listesine göre denetlendi. Her kanalın en yeni üç sürümünü tutar. Diğer makineleriniz pencereden ona güncellenebilir.
cli-update-hub-keep-failed = Bu makine Agora'nızı çalıştırıyor, ama { $version } sürümü diğer makineleriniz için tutulamadı ({ $reason }). Tutmak için burada `agora hub releases add { $version }` çalıştırın.
cli-update-agent-list-refused = Agora { $version } ile gelen kurulabilir ajan listesi saklanmadı ({ $reason }); bu makinedeki liste olduğu gibi kalıyor.
cli-update-rules-list-refused = Agora { $version } ile gelen, Agora'nın ajan ekranlarını okuma kurallarının imzalı güncellemesi saklanmadı ({ $reason }); bu makine elindeki kuralları kullanmaya devam ediyor.
cli-update-running = Bir güncelleme zaten çalışıyor. Bitmesini bekleyin ve yeniden deneyin.
cli-update-folder = Güncelleme klasörü güvenli biçimde açılamadı.
cli-update-space = Güncelleme için { $dir } klasöründe { $megabytes } MB gerekiyor. Yer açıp yeniden deneyin.
cli-update-failed = Güncelleme yapılamadı: { $reason }
cli-update-check-failed = Güncellemeler denetlenemedi. En yeni sürüm bulunamadı.
cli-update-check-folder = Yerel klasör en yeni sürümü bildiremez. `--release-url file://{ $folder }` ile belirttiğiniz klasörü kontrol edin ve sürümü `--version X.Y.Z` ile belirtin.
cli-update-release-not-found = Güncelleme yapılamadı: En yeni sürüm bulunamadı.
cli-update-too-large = Program bu güncelleme için izin verilen boyutu aşıyor. Hiçbir şey değişmedi.
cli-update-checksum = İndirilen dosya yayımlanan sağlama toplamıyla uyuşmuyor. Hiçbir şey değişmedi.
cli-update-signature = İndirilen dosyanın imzası, sabitlenmiş yayın anahtarıyla doğrulanamadı. Hiçbir şey değişmedi.
cli-update-not-published = Bu sürümü henüz hiçbir adres yayımlamamış. Hiçbir şey değişmedi.
cli-update-manifest = Sürümün imzalı listesi bu indirmeyle uyuşmuyor. Hiçbir şey değiştirilmedi.
cli-update-manifest-version = Sürümün imzalı listesi bu indirmeden farklı bir sürüm için. Hiçbir şey değiştirilmedi.
cli-update-manifest-channel = Sürümün imzalı listesi bu indirmeden farklı bir tür sürüm (kararlı ya da beta) için. Hiçbir şey değiştirilmedi.
cli-update-manifest-target = Sürümün imzalı listesinde bu tür bilgisayar için program yok. Hiçbir şey değiştirilmedi.
cli-update-version-mismatch = İndirilen program, indirildiği sürüm olduğunu söylemiyor (söylediği: { $reason }); yeni bir adla sunulmuş eski bir sürüm olabilir. Hiçbir şey değişmedi.
cli-update-version-unknown = İndirilen dosya hangi sürüm olduğunu söylemedi (bir Agora programı olmayabilir); bu yüzden kurulmadı. Hiçbir şey değişmedi.
cli-update-same = Bu zaten Agora { $version }.
cli-update-available-named = Agora { $version } hazır (şu an { $current } kullanılıyor). Kurmak için "agora update --version { $version }" çalıştırın.
cli-update-older = { $version } kuruluyor; bu, bu programdan ({ $current }) eski bir sürüm, ama adıyla istendi.
cli-update-keeper-older = { $count ->
    [one] Burada çalışan ajanlardan 1 tanesi, önceki bir sürümden kalan ajan koruyucusunda (işlem { $pid }) çalışmaya devam eder. Agora burada yeniden başladıktan sonra o ajanın durumunu yalnızca ekranından bilebilir.
   *[other] Burada çalışan ajanlardan { $count } tanesi, önceki bir sürümden kalan ajan koruyucusunda (işlem { $pid }) çalışmaya devam eder. Agora burada yeniden başladıktan sonra durumlarını yalnızca ekranlarından bilebilir.
} { $keepers ->
    [one] O koruyucu
   *[other] O koruyuculardan her biri
}, içindeki son ajanla birlikte kendiliğinden kapanır. Bir şey yapmanız gerekmez.
cli-update-keeper-unknown = { $count ->
    [one] 1 ajan, { $version } sürümünün tanımadığı bir ajan koruyucusunda çalışıyor. Çalışmaya devam eder, ama { $version } terminalini açamaz ve onun "agora down --agents" komutu bu ajanı sonlandırmaz.
   *[other] { $count } ajan, { $version } sürümünün tanımadığı bir ajan koruyucusunda çalışıyor. Çalışmaya devam ederler, ama { $version } terminallerini açamaz ve onun "agora down --agents" komutu bu ajanları sonlandırmaz.
} Yeniden görmek için { $current } sürümünü tekrar kurun.
cli-update-needs-key = Yayının imzalı olması gerekir: açık anahtarını Agora klasörüne release-key adıyla kaydedin (ya da --release-key DOSYA verin). Yalnızca sağlama toplamıyla yetinmek için --unsigned kullanın. Hiçbir şey değişmedi.
cli-update-host-refused = { $version } sürümü { $host } adresinden alınmadı: { $why ->
    [signature] imzası doğrulanamadı.
    [size] program bu güncelleme için izin verilen boyutu aşıyor.
    [checksum] bir dosya sağlama toplamıyla uyuşmadı.
    [manifest] imzalı listesi reddedildi.
    [absent] bu sürümü (henüz) yayımlamamış.
   *[fetch] eksiksiz alınamadı.
}
cli-update-host-skipped = { $version } sürümü, onu bildiren hiçbir adresten eksiksiz ve doğrulanmış olarak alınamadı; bunun yerine { $next } sürümü deneniyor.
cli-release-key-missing = Yayın anahtarı dosyası { $path } yok. Hiçbir şey yapılmadı.
cli-adapter-failed = Bağdaştırıcı kurulmadı: { $reason }
cli-adapter-no-registry = Bağdaştırıcı kataloğu belirtilmedi. --registry URL verin ya da adresini Agora klasöründeki registry-url dosyasına yazın. Hiçbir şey değişmedi.
cli-adapter-no-key = Bağdaştırıcı kataloğunun kök anahtarı sabitlenmemiş: Agora klasörüne registry-root-key adıyla kaydedin (ya da --root-key DOSYA verin). Hiçbir şey değişmedi.
cli-adapter-exists = Bu adda bir ajan tanımı zaten ajan tanımları klasöründe var ve bir bağdaştırıcı kataloğundan kurulmamış. Hiçbir şey değişmedi.
cli-adapter-about = { $name } { $version }, yayımcı { $publisher } (anahtar { $key }), sağlama toplamı { $hash }. Şunu çalıştırır: { $command }
cli-adapter-ask-new = Bu yayımcıdan daha önce bir şey kurmadınız. Kurulsun mu? [e/H]
cli-adapter-ask-known = Kurulsun mu? [e/H]
cli-adapter-declined = Hiçbir şey kurulmadı.
cli-adapter-installed = { $name } { $version } kuruldu. Yalnızca bu türde bir ajan başlatıldığında çalışır.
cli-adapter-removed = { $name } kaldırıldı.
cli-adapter-not-installed = { $name } kurulu değil.
cli-adapter-current = { $name } { $version } bağdaştırıcı kataloğundaki en yeni sürüm.
cli-adapter-none = Kurulu bağdaştırıcı yok.
cli-adapter-listed = { $name } { $version } (yayımcı { $publisher })
cli-adapter-listed-revoked = { $name } { $version } (yayıncı { $publisher }; yayıncının yetkisi güncel bağdaştırıcı kataloğunda kaldırılmış: bağdaştırıcıyı kaldırın ya da başka bir yayıncı bulun)

cli-project-identity = Proje kimliği: { $id } (klasör: { $path }). .agent-project.json dosyasını projenin diğer kopyalarıyla paylaşın.

cli-panel = Agora'nızın paneli bu makinede şu adreste açık: { $url }. Bu adresi tarayıcıda açın; sertifika gerekmez. Giriş için, her tarayıcıda olduğu gibi, Agora makinesinde "agora hub login" ile alınan kodu kullanın. Kapatmak için Ctrl+C'ye basın.
cli-panel-none = Bu makine bir Agora'ya kayıtlı değil, açılacak panel yok. Önce "agora wing enroll" ile kaydedin.
cli-panel-link = Bu makinenin Agora adresi veya sertifikası okunamıyor. "agora wing enroll" ile yeniden kaydedin.
cli-panel-port-taken = Panelin { $port } numaralı portunu başka bir program kullanıyor. O programı kapatıp "agora panel" komutunu yeniden çalıştırın; girişiniz ve cihazınız korunsun diye port değişmez.
cli-panel-no-port = Panel bu makinede bir port açamadı.
cli-panel-port-unsaved = Panelin portu kaydedilemedi; bir sonraki "agora panel" başka bir port kullanabilir ve tarayıcınız bunu yeni bir cihaz sayıp yeniden giriş ister. Bu makinedeki yerel hizmet klasörünün yazılabilir olduğunu kontrol edin.
cli-panel-unreachable = Agora bu makineden yanıt vermiyor, açılacak panel yok. Buradaki ajanlar çalışmaya devam eder.
cli-panel-kept-off = macOS `agora`yı yerel ağınızdan uzak tutuyor; Agora'nıza ulaşılamıyor, açılacak panel yok. Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da `agora`ya izin verin, sonra `agora panel` komutunu yeniden çalıştırın. Buradaki ajanlar çalışmaya devam eder.
cli-panel-untrusted = Agora'nın sertifikası bu makinenin kaydolduğu sertifikadan değil, panel açılmadı.
cli-panel-opened = Tarayıcınızda açıldı.

# ADR-0062: yalın `agora` (ön kapı), `agora web`, `agora status`, `agora down`.
frontdoor-welcome = Agora'ya hoş geldiniz. Bu makine ne yapsın?
frontdoor-choice-here = 1) Agora'yı burada başlat: ajanlarınız bu makinede çalışır, onları buradan açarsınız
frontdoor-choice-alone = 2) Yalnızca bu makine, tek başına
frontdoor-choice-join = 3) Başka bir makinede çalışan bir Agora'ya katıl
frontdoor-choose = 1, 2 ya da 3 yazıp Enter'a basın:
frontdoor-lan-question = Diğer makineleriniz bağlanabilsin mi? [e/H]
frontdoor-autostart-question = Oturum açtığınızda Agora başlasın mı? [E/h]
frontdoor-autostart-later = Agora oturum açtığınızda kendiliğinden başlamayacak. İstediğiniz zaman `agora service install` bunu ayarlar.
frontdoor-resume-question = Yeniden başlatmadan sonra ajanlar kendiliğinden geri gelsin mi? [E/h]
frontdoor-resume-off = Ajanlar yeniden başlatmadan sonra kendiliğinden geri gelmeyecek; pencere her birini geri getirmeyi önerir. `agora --resume auto --save` bunu yeniden açar.
frontdoor-resume-saved = Kaydedildi. Agora bu makinede başlarken bu seçimi kullanır. Şu an çalışıyorsa `agora down` yapılana kadar mevcut seçimi korur.
frontdoor-get-started = Agora bu makinede henüz kurulmadı. Bir terminalde `agora` çalıştırıp kurulum sorularını yanıtlayın. (Ayarlar { $path } dosyasında tutulur.)
frontdoor-set-up-by-hand = Bu makinede elle başlatılmış bir Agora zaten var ({ $path }). `agora` onu henüz devralmıyor: `agora hub run` ve `agora wing run` ile devam edin ya da `agora` yeni bir kurulum yapsın diye AGORA_HOME değişkenini yeni bir klasöre yöneltin.
frontdoor-saved = { $path } dosyasına kaydedildi.
frontdoor-bad-machine-file = Agora, { $path } içindeki ayarları okuyamadı. Değişiklik yapmadan önce bir kopyasını saklayın. Dosyayı okuyabildiğinizi kontrol edin, varsa hataları düzeltin ve `agora` komutunu yeniden çalıştırın.
frontdoor-not-set-up = Agora bu makinede henüz kurulmadı. Önce `agora` çalıştırın.
frontdoor-no-port = { $port } ve sonrasında boş port bulunamadı.
frontdoor-windows-path = Windows Agora’yı başlatamadı. Hizmet klasörünün yolu { $length } karakter uzunluğunda. Bu Windows işlemi için { $limit } karakterden kısa olmalı. AGORA_HOME için daha kısa bir yol kullanın.
frontdoor-failed = Agora başlatılamadı: { $reason }
frontdoor-lock-busy = Başka bir süreç { $path } dosyasını 10 saniyeden uzun süredir tutuyor (durdurulmuş ya da takılmış olabilir), bu yüzden Agora çalışanları değiştirmedi. `agora status` ile bulun ya da kapatın ve yeniden deneyin.
frontdoor-lock-unsafe = { $path } (ya da klasörü) bir bağlantı, başka bir dosyanın ikinci adı ya da düz bir dosya veya klasör değil, bu yüzden Agora onu kullanmadı. Kaldırın, Agora yenisini oluşturur.
frontdoor-lock-not-yours = { $path } (ya da klasörü) başka bir kullanıcıya ait, bu yüzden Agora onu kullanmadı. Kaldırın ya da kullanıcınıza geri verin.
frontdoor-role-hub = Agora
frontdoor-address-busy = { $addr } kullanımda. Bu portu boşaltın ya da `agora --listen 127.0.0.1:PORT` komutunda PORT yerine boş bir port numarası yazın.
cli-listen-address-busy = { $addr } kullanımda. `agora status` ile kontrol edin veya `--listen` ile başka bir port seçin (örneğin `--listen 127.0.0.1:7445`).
status-hub-busy = Agora burada çalışmıyor. { $addr } kullanımda.
status-hub-manual = Elle başlatılan Agora { $addr } adresinde çalışıyor.
status-hub-unverified = { $addr } kullanımda. Bu adresi elle başlatılmış bir Agora ya da başka bir program kullanıyor olabilir.
frontdoor-role-node = yerel hizmet
frontdoor-role-standby = yedek kopya
frontdoor-starting = { $role } başlatılıyor…
frontdoor-in-job = { $role } kendisini başlatan terminalin iş nesnesinden (job) ayrılamadı; bu yüzden o terminal kapanınca o da kapanır. Çalışmaya devam etmesi için `agora` komutunu o işin dışındaki bir terminalden (ya da bir hizmetten) başlatın.
frontdoor-not-ready = { $role } { $seconds } sn içinde başlamadı. Yazdıkları { $log } dosyasında.
frontdoor-node-still-starting = Hâlâ açılıyor. Yanıt vermeyen bir proje klasörünü bekliyor olabilir (örneğin artık bağlı olmayan bir ağ sürücüsünde); öyleyse en geç bir dakika içinde o klasör olmadan devam eder. Ne zaman çalıştığını `agora status` söyler.
frontdoor-not-linked = Bu makine { $seconds } sn içinde Agora'ya bağlanamadı. Yazdıkları { $log } dosyasında.
frontdoor-running = Agora bu makinede çalışıyor. Bu pencereyi kapatsanız da çalışmaya devam eder; `agora status` durumu gösterir, `agora down` durdurur.
frontdoor-running-in-job = Agora şimdilik bu makinede çalışıyor, ancak yukarıda yazdığı gibi onu başlatan terminal kapanınca durur. `agora status` durumu gösterir, `agora down` durdurur.
frontdoor-web-failed = Tarayıcıda oturum açılamadı: { $reason }. `agora web` komutunu yeniden çalıştırın; `agora status` Agora'nın çalışıp çalışmadığını gösterir.
frontdoor-web-opened = Agora tarayıcınızda, oturum açılmış olarak açıldı.
frontdoor-web-url = Oturum açmak için bu adresi tarayıcınızda açın (bir kez, 10 dakika geçerli; süresi dolduysa `agora web` komutunu yeniden çalıştırın): { $url }
frontdoor-web-certificate = Tarayıcınız sertifika için uyarabilir: Agora bu bilgisayar için kendi sertifikasını oluşturdu. Uyarıyı yalnızca şu adres için geçin: { $address }
frontdoor-desktop-opened = Agora uygulaması ({ $app }) { $hub } adresindeki Agora'da açıldı. Bağlanma ekranını gösterirse oradaki Agora sertifikası parmak izi { $fingerprint } olmalıdır. Öyleyse Bağlan'a basın. Uygulamada zaten kayıtlı bir Agora varsa onun yerine o açılır.
frontdoor-desktop-failed = Agora uygulaması ({ $app }) başlatılamadı: { $reason }. Agora bunun yerine tarayıcınızda açılıyor.
frontdoor-desktop-missing = Agora uygulaması bu makinede kurulu değil. Sisteminize uygun olanı { $url } adresinden alın (her sürümün yanındaki kurulum dosyası). Agora bunun yerine tarayıcınızda açılıyor.
status-machine = Bu makinenin Agora'sı ({ $path }); arayüz: { $ui }
status-running = { $role } çalışıyor (süreç { $pid }, sürüm { $version })
status-running-supervised = { $role } çalışıyor (süreç { $pid }, sürüm { $version }; gözeticisi süreç { $supervisor })
status-login-none = { $role }: bu makinede Agora'nın kendi oturum açma hizmeti kurulu değil (`agora service install` kurar).
status-login-other-folder = { $role }: oturum açma hizmeti ("{ $name }") { $folder } klasöründeki Agora'yı başlatıyor, { $home } klasöründekini değil.
status-running-other = { $role } çalışıyor (`agora` tarafından başlatılmadı)
status-running-other-build = { $installed } sürümü kurulu ama hâlâ { $running } sürümü çalışıyor. Yeniden başlattığınızda (`agora down`, ardından `agora`) kurulu sürüm çalışır.
status-running-other-build-root = { $installed } sürümü kurulu ama hâlâ { $running } sürümü çalışıyor. Oturum hizmeti, Linux root güncelleyicisinin tuttuğu kopyayı çalıştırır; bu yüzden yeniden başlatmak sürümü değiştirmez. Root güncelleyicisinin ne durumda olduğunu görmek için `agora doctor` çalıştırın.
status-running-other-build-root-stuck = { $installed } sürümü kurulu ama hâlâ { $running } sürümü çalışıyor. Yeni sürüm Linux root güncelleyicisini bekliyor, ancak güncelleyiciyi başlatan bir şey yok. Bir yönetici `sudo systemctl start agora-root-step.service` komutuyla başlatabilir; Agora'yı yeniden başlatmak sürümü değiştirmez.
status-standby-not-started = Yedek kopya: henüz başlamadı.
status-standby-stopped = Yedek kopya: çalışmıyor.
status-takeover-refused = Devralmaya hazır değil. { $reason ->
    [cli-takeover-standby-revoked] Bu makine kaldırıldı.
    [cli-takeover-standby-no-copy] Burada yedek kopya yok.
    [cli-takeover-standby-diverged] Son güncelleme kopyaya uygulanamadı.
    [cli-takeover-standby-broken] Bu makine kopyayı okuyamıyor veya yazamıyor.
    [cli-takeover-standby-schema] Kopyayı okumak için bu makinedeki Agora’yı güncelleyin.
    [cli-takeover-standby-other-group] Kopya başka bir Agora’ya ait.
    [cli-takeover-standby-newer] Bu makinede daha yeni bir adres kayıtlı.
   *[other] Bu makine kopyanın durumunu doğrulayamıyor.
  }
status-takeover-no-commit = Devralmaya hazır değil. Kopyanın ilk kez güncellenmesini bekleyin.
status-takeover-address = Devralmaya hazır değil. Burada geçerli bir kayıtlı adres yok. İlk makinede `agora hub record` ile adresi kontrol edin.
status-takeover-signer = Devralmaya hazır değil. Bu makine, imzalayan cihaza güvenmediği için adresi reddetti. Önce cihazın parmak izini doğrulayın.
status-takeover-terminal = Devralmaya hazır değil. Burada `agora tui --hub HOST:PORT --ca FILE --code CODE` ile sahip olarak oturum açın. Parmak izini doğruladıktan sonra bu terminale güvenin.
status-takeover-trust = Devralmaya hazır değil. Bu makine güven kayıtlarını okuyamıyor.
status-takeover-link = Devralmaya hazır değil. Bu makine bağlantı bilgilerini okuyamıyor.
status-takeover-folder = Otomatik devralma yapılamıyor. { $dir } klasörü kullanımda veya erişilemiyor. Klasörü olduğu gibi bırakın ve başka bir makinenin devralıp devralmadığını kontrol edin. Elle devralmanız hâlâ gerekiyorsa --hub-dir DIR ile yeni, boş bir klasör kullanın.
status-takeover-local = İlk makine kaybedilirse elle devralmaya hazır. Kopya devralma sırasında kontrol edilecek. Son değişiklikler eksik olabilir.
status-takeover-behind = İlk makine kaybedilirse elle devralmaya hazır. Son bağlantıda kopya en az { $count } güncelleme gerideydi.
status-takeover-unknown = İlk makine kaybedilirse elle devralmaya hazır. Kopyanın ne kadar geride olduğu bilinmiyor.
status-standby-following = Yedek kopya: Agora'yı izliyor; { $pos } konumu { $seconds } sn önce kaydedildi.
status-standby-following-first = Yedek kopya: { $seconds } sn önce bağlandı; henüz bir şey kaydedilmedi.
status-standby-down = Yedek kopya: { $seconds } sn'dir bağlı değil ({ $detail }); yeniden bağlanılıyor.
status-standby-refused = Yedek kopya: Agora { $seconds } sn'dir ona hizmet vermiyor ({ $code }); kopya tutuluyor, her 10 dakikada bir yeniden soruluyor.
status-standby-revoked = Yedek kopya: Agora { $seconds } sn önce bu makinenin kaldırıldığını söyledi; kopya { $dir } içinde tutuluyor. Gitmesi gerekiyorsa elle kaldırın.
status-standby-withdrawn = Yedek kopya: { $seconds } sn önce silindi; sahip bu makinenin iznini geri aldı ({ $device } imzaladı).
status-standby-diverged = Yedek kopya: { $seconds } sn önce Agora'nın gönderdiğini almadı ({ $detail }); yeniden soruluyor.
status-standby-copy-broken = Yedek kopya: { $seconds } sn önce { $dir } içinde okunamadı ya da yazılamadı.
status-stopped = { $role } çalışmıyor
status-hub-stepped-down = Bu makine görevi devretti ve artık isteklere yanıt vermiyor. Agora’nız "{ $name }" makinesine taşındı (dönem { $epoch }).
status-hub = dinlediği adres { $addr }; veri klasörü { $dir }
status-hub-next = şu anda { $addr } adresini dinliyor. Sonraki başlangıçta: { $next }. Veri klasörü: { $dir }
status-hub-configured = sonraki başlangıçta { $next } adresini dinleyecek şekilde ayarlandı. Veri klasörü: { $dir }
status-hub-raise-too-slow = { $version } sürümü kalmadı: Agora'nızın veritabanını ona hazırlamak bir dakika içinde bitmedi. Hiçbir şey kaybolmadı, önceki sürüm çalışıyor. Sonraki sürüm yeniden dener.
status-hub-database-kept = Son güncelleme Agora'nızın veritabanını değiştirdi. Önceki hâli { $path } yolunda { $days } gün daha saklanır ve o zamandan beri silinenleri hâlâ içerebilir.
status-hub-audit-counts = Agora'nız { $since } dakika önce başladığından beri komut etkinlik günlüğü: yeniden deneme { $delayed }; henüz yazılamayan kayıt { $lost }.
status-hub-audit-unknown = Etkinlik günlüğü yazma sayıları bilinmiyor (Agora'nız henüz bildirmedi veya durum dosyası okunamıyor).
# ADR-0086 Amendment E (t-3558 S1): otomatik devir yalnızca izleniyor, hiçbir şey yapılmıyor. Hep "olurdu": hiçbir şey duraklamadı.
status-hub-takeover-watch-none = Otomatik devir kapalı. Bu { $machines } makineyle açık olsaydı Agora'nız son { $minutes } dakikada hiç duraklamazdı; şu an { $machines } makineden { $heard } tanesini duyuyor. Bu makineyi ve yedek kopyası çalışan her makineyi (o makinede `agora hub standby enable`) duyar; yalnızca bağlı olan bir makine sayılmaz.
status-hub-takeover-watch = Otomatik devir kapalı. Bu { $machines } makineyle açık olsaydı Agora'nız son { $minutes } dakikada { $lapses ->
    [one] bir kez
   *[other] { $lapses } kez
    } duraklardı (en uzunu { $longest } sn, sonuncusu { $ago } dakika önce); şu an { $machines } makineden { $heard } tanesini duyuyor. Bu makineyi ve yedek kopyası çalışan her makineyi (o makinede `agora hub standby enable`) duyar; yalnızca bağlı olan bir makine sayılmaz.
status-hub-takeover-on = Otomatik devir açık: Agora'nız makinelerinin çoğunu duyduğu sürece hizmet verir; şu an { $machines } makinesinden { $heard } tanesini duyuyor. Bunlardan bu makineyi ve yedek kopyası çalışan her birini duyar; yalnızca bağlı olan bir makine sayılmaz.
status-hub-takeover-paused = Agora'nız duraklatıldı: otomatik devir açık ve { $machines } makinesinden { $heard } tanesini duyuyor. Bunlardan bu makineyi ve yedek kopyası çalışan her birini duyar; yalnızca bağlı olan bir makine sayılmaz. Hep yalnızca tek bir makine hizmet versin diye, { $need } makineyi duyunca pencerelere ve makinelere yeniden hizmet verir. { $ago } dakikadır duraklatılmış. Ajanlarınız çalışmaya devam eder.
status-hub-record-offer-refused = Bu makineden otomatik devri kapatma isteğiniz { $ago } dakika önce reddedildi: { $reason }
status-standby-silences-none = Agora'nızdan 90 sn ya da daha uzun sessizlik: son { $minutes } dakikada hiç yok.
status-standby-silences = Agora'nızdan 90 sn ya da daha uzun sessizlik: son { $minutes } dakikada { $count } (en uzunu { $longest } sn, sonuncusu { $ago } dakika önce bitti).
status-standby-silences-ongoing = Agora'nızdan 90 sn ya da daha uzun sessizlik: son { $minutes } dakikada { $count } (en uzunu { $longest } sn); biri { $seconds } sn'dir sürüyor.
status-node-linked = { $hub } adresine { $id } olarak bağlı
status-node-linked-elsewhere = bu makine artık { $hub } adresine kayıtlı. Yeni bağlantıyı kullanmak için bu makinede önce `agora down`, ardından `agora` çalıştırın.
status-node-not-linked = bir Agora'ya bağlı değil
status-node-connecting = { $hub } adresine henüz bağlı değil: yerel hizmet başladı ve bağlanmayı deniyor
status-node-link-unknown = { $hub } bağlantısı bilinmiyor: yerel hizmet bunu kaydetmemiş, çünkü eski bir sürüm ya da diskine yazamıyor
status-node-link-unreachable = { $hub } adresine bağlı değil: bu makine ona ulaşamıyor ({ $reason })
status-node-link-unreachable-macos = { $hub } adresine bağlı değil: macOS ona giden yolu engelliyor ({ $reason }). Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da `agora`ya izin verin, sonra yerel hizmeti bir kez daha yeniden başlatın.
status-node-link-not-permitted = { $hub } adresine bağlı değil: bu makine bağlantıya izin vermedi ({ $reason })
status-node-link-not-permitted-macos = { $hub } adresine bağlı değil: macOS bağlantıya izin vermedi ({ $reason }). Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da `agora`ya izin verin, sonra yerel hizmeti bir kez daha yeniden başlatın.
status-node-link-refused = { $hub } adresine bağlı değil: o adreste dinleyen yok ({ $reason })
status-node-link-certificate = { $hub } adresine bağlı değil: Agora'nın sertifikasına bu makine güvenmiyor ({ $reason })
status-node-link-hub-refused = { $hub } adresine bağlı değil: Agora bu makineyi reddetti (kod { $reason })
status-node-link-machine-certificate = { $hub } adresine bağlı değil: Agora yanıt verdi ama bu makinenin sertifikasını kabul etmiyor ({ $reason }). Bu makineyi yeniden katın: Agora'nızın çalıştığı makinede "agora hub code" komutunu çalıştırın, sonra burada yeni kodla "agora wing enroll" komutunu çalıştırın.
status-node-link-closed = { $hub } adresine bağlı değil: Agora bağlantıyı kapattı; yerel hizmet yeniden deniyor
status-node-link-event-refused = { $hub } adresine bağlı değil: Agora'nız bu makineden gelen { $reason } numaralı güncellemeyi saklayamadı, çünkü o numarayla farklı bir güncelleme zaten var. Yerel hizmet yeniden denemeden önce en çok bir saat bekler; ajanları çalışmaya devam eder.
status-node-link-record-unreadable = { $hub } adresine bağlı değil: bu makine hangi Agora'yı izlediğini söyleyen dosyayı, veri klasöründeki "hub-record" dosyasını okuyamıyor ({ $reason }). Ajanları çalışmaya devam ediyor. Dosyayı kullanıcınız için okunabilir yapın; bağlantı kendiliğinden geri gelir.
status-node-link-record-not-set-aside = { $hub } adresine bağlı değil: bu makine artık başka bir Agora'ya ait ve veri klasöründeki "events" içinde duran önceki etkinlik kaydı kenara alınamadı ({ $reason }). Ajanları çalışmaya devam ediyor. Diskte yer olduğundan ve klasöre kullanıcınızın yazabildiğinden emin olun; bağlantı kendiliğinden geri gelir.
status-node-link-other = { $hub } adresine bağlı değil: { $reason }
status-agents = çalışan ajan: { $count }
status-holder-refused = bu makinenin ajan koruyucusu ({ $pid } numaralı süreç) çok eski ve kullanılmıyor: { $count ->
    [one] tuttuğu 1 ajan
   *[other] tuttuğu { $count } ajan
} "agora down --agents" komutuna kadar görünmeden çalışmaya devam eder; { $beside ->
    [yes] yeni ajanlar yeni bir koruyucuya girer
   *[no] bu arada yeni ajanlar koruyucusuz çalışır
}
status-node-not-answering = Şu anda yanıt vermiyor. Bu durum sürerse `agora doctor` çalıştırın.
status-agents-held = yeniden başlatırsanız çalışmaya devam edecek ajan: { $count }
status-agents-kept = Yerel hizmet olmadan çalışmaya devam eden ajan: { $count } (`agora` onları geri alır, `agora down --agents` durdurur)
status-message-tools-allowed = Buradaki Claude Code ajanları mesajları sormadan okur ve gönderir (`agora wing message-tools ask` geri alır)
status-log = günlük: { $log }
status-update-auto-on = Agora'nızdan kendini güncelliyor (update.auto = { $channel })
status-update-auto-off-channel = update.auto = { $auto } bir şey yapmıyor: bu yerel hizmetin izlediği kanal (update.channel) değil ve kanal asla değiştirilmez
status-update-auto-off-supervisor = update.auto = { $auto } bir şey yapmıyor: yerel hizmet, güncellemeyle yeniden başlatan bir hizmette çalışmıyor; hizmetini bir kez yeniden başlatın (`agora down`, sonra `agora`)
status-update-auto-off-unreadable = update.auto bir şey yapmıyor: yerel hizmetin ilke dosyası okunamadı
status-hub-record = Kayıtlı Agora adresi: dönem { $epoch }, kayıt { $serial }, cihazınız { $device } tarafından onaylandı
status-hub-record-conflict = Çelişen bir kayıtlı Agora adresi reddedildi: dönem { $epoch }, kayıt { $serial } için başka bir kayıt, cihaz { $device } ({ $when }); bu makine elindekini tuttu
status-hub-record-other-group = başka bir Agora'nın kayıtlı Agora adresi reddedildi (dönem { $epoch }, kayıt { $serial }, cihaz { $device }, { $when })
status-hub-record-trust-file = Kayıtlı Agora adresi reddedildi ({ $when }), çünkü bu makine { $file } dosyasını okuyamıyor; dosya düzelene kadar Agora başka bir makineye taşınırsa onu izlemez. Bu makinenin veri klasöründe bozuk satırı düzeltin ya da çıkarın (diğerlerini koruyun) veya dosyayı bir yedekten geri yükleyin; dosyanın tamamını asla silmeyin
status-hub-record-untrusted = Kayıtlı Agora adresi reddedildi: kaydı { $device } cihazı imzalamış ({ $when }) ve bu makine o cihaza kendi cihazlarınızdan biri olarak güvenmiyor; bu yüzden Agora başka bir makineye taşınırsa onu izlemez. Burada `agora wing trust --from-hub` çalıştırın, gösterdiği parmak izini o tarayıcıdaki "Bu cihaz" ile karşılaştırın ve e ile onaylayın
status-notice-left-in-box = eski bir Agora sürümü { $agents } ajanlarının giriş kutusuna bir bekleyen mesaj bildirimi yazdı ve hiç göndermedi, bu yüzden onlara yeni bildirim ulaşmıyor: her birinin terminalinde Enter'a basın ya da kutuyu temizleyin
status-hub-record-not-reached = { $epoch }. dönemin Agora'sını ({ $name }) izliyor, henüz ulaşılamadı: bu makine önceki Agora'yı reddediyor ve bunu denemeyi sürdürüyor
status-update-auto-last-done = kendi yaptığı son güncelleme: { $version }, { $hours ->
    [0] bir saatten kısa süre önce
   *[other] { $hours } sa önce
}
status-update-auto-last-put-back = kendi yaptığı son güncelleme ({ $version }) başlamadı ve geri alındı ({ $hours ->
    [0] bir saatten kısa süre önce
   *[other] { $hours } sa önce
}); o sürüm bir daha uygulanmaz
down-stopped = { $role } durduruldu (süreç { $pid }).
down-stopped-supervised = { $role } ve gözeticisi durduruldu (süreç { $pid }).
down-failed = { $role } durdurulamadı: { $reason }
down-end-by-hand = Böyle kalırsa { $pid } numaralı süreci kendiniz sonlandırabilirsiniz. Sonra Agora'yı `agora` ile yeniden başlatın.
down-still-running = durması istendikten 10 saniye sonra hâlâ çalışıyordu
down-lock-busy = Süreç durdu, ama başka bir süreç { $path } dosyasını 10 saniyeden uzun süredir tutuyor (durdurulmuş ya da takılmış olabilir), bu yüzden eski kilit dosyası kaldı: zararsız, bir sonraki başlatma onu değiştirir. O süreci bulun ya da kapatın.
down-nothing = Durdurulacak bir şey yok: `agora` şu anda çalışan hiçbir şey başlatmamış.
down-agents-kept = { $count } ajan çalışmaya devam ediyor. `agora` onları geri alır; `agora down --agents` durdurur.
down-agents-stopped = { $count } ajan durduruldu.
down-holder = ajanların koruyucusu
down-holder-silent = Ajanların koruyucusu yanıt vermiyor. Ajanlar doğrudan sonlandırılıyor.
down-holder-forced = Ajanların koruyucusu sonlandırıldı.
down-holder-unproved = { $path } klasöründe bir ajan koruyucusu yanıt veriyor ama hangi süreç olduğu doğrulanamadı. Ona ve ajanlarına dokunulmadı. agora komutunu çalıştırıp o ajanları orada durdurun.
down-agent-ended = { $agent } ajanı sonlandırıldı (süreç { $pid }).
down-agent-unproved = { $agent } ajanına bir şey gönderilmedi: { $pid } numaralı sürecin hâlâ onun için başlatılan süreç olduğu doğrulanamadı. Terminali koruyucuyla birlikte kapanır, bu yüzden sona ermiş olabilir. O sürece bakın; süreç o ajansa kendiniz sonlandırın.
down-agent-running = { $agent } ajanı (süreç { $pid }) sonlandırılması istendiği hâlde hâlâ çalışıyor.
down-agents-unknown = Hangi ajanları tuttuğu okunamadı, bu yüzden hiçbir şey sonlandırılmadı. Koruyucuyu kendiniz sonlandırabilirsiniz (süreç { $pid }); Linux ve macOS'ta ajanları onsuz çalışmaya devam edebilir.
service-description = Oturum açtığınızda Agora { $role } sürecini başlatır (ve çalışır tutar).
service-unsupported = Oturum açınca Agora'yı başlatma bu sistemde henüz yok. Oturum açtıktan sonra `agora` ile başlatın.
service-registering = { $role } oturum açtığınızda başlasın diye "{ $name }" kaydediliyor. Çalıştırdığı komut: { $command }
service-path-not-interactive = Bu komut bir terminalden çalıştırılmadı; bu yüzden servisin aldığı PATH, kabuğunuzun açılırken eklediği klasörleri (örneğin ~/.bashrc içindekileri) içermeyebilir. Programı yalnızca böyle bir klasörde olan bir ajan kurulu değil görünür. `agora service install` komutunu bir terminalden yeniden çalıştırın ya da klasörü ~/.profile dosyasına ekleyin.
service-installed = { $role } artık oturum açtığınızda başlıyor ("{ $name }") ve şimdi de başlatıldı.
service-already = { $role } zaten oturum açtığınızda başlıyor ("{ $name }"); hiçbir şey değişmedi. Yeniden kaydetmek için önce `agora service remove` çalıştırın.
service-already-other-folder = { $role } için oturum açılış hizmeti ("{ $name }") { $folder } klasöründeki Agora'yı başlatıyor, { $home } klasöründekini değil. Hiçbir şey değiştirilmedi. Oturum açtığınızda bunun başlaması için önce `agora service remove`, sonra `agora service install` çalıştırın.
service-updated = { $role } hizmeti ("{ $name }") eski ayarlarla kurulmuştu; dosyası güncellendi. Çalışan hizmet, siz yeniden başlatana kadar eski ayarlarla sürer: `systemctl --user restart { $name }`.
service-installed-running = { $role } artık oturum açtığınızda başlıyor ("{ $name }"). Zaten çalışıyor (süreç { $pid }), bu yüzden yeniden başlatılmadı.
service-installed-not-started = { $role } artık oturum açtığınızda başlıyor ("{ $name }"), ama şimdi başlatılamadı: { $reason }. `agora` onu başlatır.
service-bad-path = "{ $path }" oturum açılış kaydına konamıyor: `%` içeriyor (sistem bunu bir değişken sanar) ya da taşıyamadığı karakterler var. Agora'yı ya da klasörünü sade bir yola taşıyın.
supervise-log-link = { $log } günlüğü (ya da klasörü) bir bağlantı, başka bir dosyanın ikinci adı ya da size ait düz bir dosya değil, bu yüzden gözetici ona yazmaz. Onu kaldırın, `agora` yenisini oluşturur.
service-install-failed = "{ $name }" kaydedilemedi: { $reason }
service-removed = "{ $name }" kaldırıldı: { $role } artık oturum açtığınızda başlamıyor.
service-removing-other-folder = "{ $name }", { $folder } klasöründeki Agora'yı başlatıyor, { $home } klasöründekini değil. Şimdi kaldırılıyor; o Agora bu hizmetle çalışıyorsa durur. { $home } klasöründeki { $role } olduğu gibi kalır.
service-none = { $role } oturum açınca başlayacak şekilde ayarlı değildi.
service-remove-failed = "{ $name }" kaldırılamadı: { $reason }
service-status-installed = { $role } oturum açtığınızda başlıyor ("{ $name }").
service-status-other-folder = { $folder } klasöründeki Agora'yı başlatıyor, { $home } klasöründekini değil.
service-status-disabled = { $role } oturum açınca başlayacak şekilde ayarlı ("{ $name }"), ama bu, sistem ayarlarında kapatılmış.
service-status-not-installed = { $role } oturum açınca kendiliğinden başlamıyor (`agora service install` bunu ayarlar).
service-status-failed = "{ $name }" okunamadı: { $reason }
service-status-running = şu anda çalışıyor (süreç { $pid })
service-status-stopped = şu anda çalışmıyor
service-unavailable = Oturum açınca Agora'yı başlatma bu makinede kullanılamıyor: Linux'ta systemd'nin kullanıcı hizmetleri (`systemctl`) gerekiyor ve bulunamadı; macOS'ta oturumunuz gerekiyor (ekranda oturum açın; yalnızca SSH yetmez). Oturum açtıktan sonra `agora` ile başlatın.
service-no-user-manager = "{ $name }" için kullanıcınızın hizmet yöneticisine ulaşılamadı: bu oturumda systemd kullanıcı veri yolu yok (örneğin `su` ya da kullanıcı yöneticiniz çalışmıyorken açılmış bir SSH oturumu) ya da macOS'ta oturum yok (ekranda oturum açık değilken bağlanılmış bir SSH oturumu). Bu makinede oturum açıp yeniden deneyin; hiçbir şey değiştirilmedi.
service-setup-no-manager = Bu oturumda otomatik başlatma ayarlanamadı. Agora şu anda çalışıyor ancak oturum açtığınızda `agora` komutunu çalıştırmanız gerekecek.
service-in-the-way = { $path } bir bağlantı ya da düz bir dosya değil, bu yüzden Agora onu değiştirmiyor. Saklamanız gereken bir şey değilse silin ve yeniden deneyin.
service-bad-path-control = "{ $path }" oturum açılış kaydına konamıyor: satır sonu ya da başka bir denetim karakteri içeriyor. Agora'yı ya da klasörünü sade bir yola taşıyın.
service-bad-path-relative = "{ $path }" oturum açılış kaydına konamıyor: tam yol değil. Agora'yı tam yoluyla çalıştırın ya da klasörünü tam yolla belirtin.
service-not-ours = "{ $name }" bu makinede zaten kurulu, ama Agora tarafından değil ({ $path }); bu yüzden Agora ona hiç dokunmuyor: değiştirmiyor, durdurmuyor, kaldırmıyor. Agora'nın kurmasını istiyorsanız önce onu kendiniz kaldırın ya da adını değiştirin.
service-root = `agora service` kendi kullanıcınız için bir oturum açılış hizmeti kurar, bu yüzden root olarak (`sudo` ile) çalışmaz. `sudo` olmadan kendiniz çalıştırın; hiçbir şey değiştirilmedi.
service-no-config-folder = Oturum açılış hizmetleriniz için bir klasör yok: ne XDG_CONFIG_HOME ne de HOME tam bir yol gösteriyor. HOME'u ayarlayıp yeniden deneyin; hiçbir şey değiştirilmedi.
service-not-loaded = Yeniden yüklemeden sonra systemd "{ $name }" birimini { $path } konumunda bulamadı; kullanıcı birimlerini başka bir klasörden okuyor (kendi XDG_CONFIG_HOME'u). Hiçbir şey kaydedilmedi.
service-overridden = "{ $name }" yalnızca Agora'nın yazdığını çalıştırmayacaktı: systemd ayrıca { $paths } dosyalarını da okuyor ve bu dosyalar hizmetin ne çalıştıracağını değiştirebilir. Hiçbir şey kaydedilmedi. Gerekmiyorsa bu dosyaları kendiniz kaldırın ya da taşıyın ve yeniden deneyin.
service-drop-ins-left = "{ $name }" birimini değiştiren şu dosyaları Agora yazmadı, oldukları gibi bırakıldı: { $paths }
service-bad-path-backslash = "{ $path }" oturum açılış kaydına konamıyor: ters eğik çizgi (\) içeren bir klasör systemd birimine güvenle yazılamaz. Agora'nın klasörünü ters eğik çizgi içermeyen bir yola taşıyın.
service-bad-program = "{ $path }" systemd tarafından başlatılamaz: programın yolu tırnak ya da ters eğik çizgi içeriyor. Agora'yı bunları içermeyen bir yola taşıyın.
service-turned-off-in-settings = "{ $name }", Sistem Ayarları > Genel > Giriş Öğeleri ve Uzantılar ("Arka Planda İzin Ver") bölümünde kapalı ve onu yalnızca siz orada açabilirsiniz. Açın, sonra `agora service install` komutunu yeniden çalıştırın; hiçbir şey değiştirilmedi.
service-was-off = { $role } oturum açınca başlayacak şekilde ayarlıydı ("{ $name }") ama bu kapatılmıştı; yeniden açılıyor.
service-already-overridden = { $role } oturum açtığınızda başlayacak şekilde ayarlı ("{ $name }"), ama systemd ayrıca { $paths } dosyalarını da okuyor ve bu dosyalar hizmetin ne çalıştıracağını değiştirebilir. Hiçbir şey değiştirilmedi; gerekmiyorsa bu dosyaları kendiniz kaldırın ya da taşıyın.
service-status-overridden = systemd bunun için ayrıca { $paths } dosyalarını da okuyor; bu dosyalar hizmetin ne çalıştıracağını değiştirebilir
service-linger-hint = Bu, Agora'yı oturum açtığınızda başlatır. Oturum açmadan, makine açılınca başlaması için `loginctl enable-linger` komutunu kendiniz çalıştırın; Agora bunu yapmadı.
supervise-not-bound = { $role } başlatılmıyor: bu sistem onun gözeticisine bağlanmasına izin vermedi, bu yüzden `agora down` onu durduramazdı. Elle başlatın ({ $role_id ->
    [hub] `agora hub run`
    [node] `agora wing run`
   *[standby] `agora hub standby run`
}) ya da bunu bildirin.
supervise-stop-request = Gözetici: durdurulması istendi; { $role } de onunla birlikte durduruldu.
supervise-stopped = Gözetici: { $role } durdu (çıkış kodu 0); yeniden başlatılmıyor.
supervise-already-running = Gözetici: { $role } burada zaten çalışıyor (bu gözetici başlatmadı), bu yüzden ikincisi başlatılmıyor.
supervise-lost-lock = Gözetici: { $role } kilidi artık bu gözeticiyi göstermiyor (`agora down` çalıştı ya da başka biri devraldı), bu yüzden { $role } yeniden başlatılmıyor.
supervise-lock-held = Bu Agora klasöründe { $role } ile zaten başka bir süreç (süreç { $pid }) ilgileniyor; bu gözetici kapanıyor.
supervise-standby-not-listed = Bu makine artık yedek kopya tutmuyor (`agora hub standby disable`), bu yüzden yedek başlatılmıyor. Kalan bir oturum hizmeti varsa `agora service remove` ile kaldırın.
status-restarting = { $role } çalışmıyor: çöktü ({ $end }) ve gözeticisi (süreç { $pid }) onu birazdan yeniden başlatacak (yeniden başlatma: { $count }/{ $max }).
status-waiting-space = { $role } çalışmıyor: diskinde boş yer açılmasını bekliyor. Gözeticisi (süreç { $pid }) her dakika bakar ve yer açılınca onu başlatır.
status-restarts = son { $window } dakikada { $count } kez yeniden başlatıldı; son çökme: { $end }, { $minutes ->
    [0] bir dakikadan kısa süre önce
   *[other] { $minutes } dk önce
  }
status-gave-up = { $role } { $max } yeniden başlatmadan sonra yine çöktü ve bir daha başlatılmadı ({ $end }, { $minutes ->
    [0] bir dakikadan kısa süre önce
   *[other] { $minutes } dk önce
  }). Nedeni günlüğünde yazıyor; `agora` onu yeniden başlatır.
status-refused = { $role } başlar başlamaz kapandı ({ $end }, { $minutes ->
    [0] bir dakikadan kısa süre önce
   *[other] { $minutes } dk önce
  }), bu yüzden yeniden başlatılmadı. Nedeni günlüğünde yazıyor; `agora` yeniden dener.
supervise-end-code = çıkış kodu { $code }
supervise-end-signal = { $signal } sinyali
supervise-refused = Gözetici: { $role } başladıktan { $seconds } sn sonra kapandı ({ $end }); bu bir çökme sayılamayacak kadar erken, bu yüzden yeniden başlatılmıyor. Nedeni yukarıda.
supervise-restarting = Gözetici: { $role } { $seconds } sn çalıştıktan sonra kapandı ({ $end }); { $wait } sn sonra yeniden başlatılıyor ({ $minutes } dakikada yeniden başlatma: { $count }/{ $max }).
supervise-gave-up = Gözetici: { $role } { $minutes } dakikada { $max } yeniden başlatmadan sonra yine kapandı ({ $end }); vazgeçiliyor. `agora` onu yeniden başlatır.
supervise-no-space = Gözetici: { $role }, diski doluyken çalışamıyor. Yer açılana kadar yeniden başlatılmıyor; buna her dakika bakılıyor.
supervise-space-again = Gözetici: diskte yeniden yer var; { $role } şimdi başlatılıyor.
supervise-update-restart = Gözetici: { $role }, { $version } sürümünü yerine koydu ve onu başlatmak için kapandı; şimdi yeniden başlatılıyor.
supervise-updated = Gözetici: { $version } sürümündeki { $role } başladı; güncelleme tamam.
supervise-put-back = Gözetici: { $version } sürümündeki { $role } zamanında başlamadı; önceki program geri kondu ve yeniden başlıyor. Bu sürüm burada bir daha uygulanmaz.
supervise-went-back = Gözetici: Agora'nız { $version } sürümünden geri döndüğü için o sürümdeki { $role } durduruldu; diskteki program hemen yeniden başlıyor.
supervise-asked-restart = Gözetici: { $role } olduğu gibi yeniden başlamayı istedi (pencereden); hemen yeniden başlıyor.
supervise-handoff-lost = { $role }, gözeticisi başlatılırken durduruldu (`agora down` çalıştı), bu yüzden başlatılmıyor.
cli-node-policy-unreadable = node.policy_not_understood: ilke dosyası okunamıyor; okunabilene kadar hiçbir ajan sormadan başlatılamaz.
cli-node-policy-not-understood-named = node.policy_not_understood: ilke dosyasında bu makinenin anlamadığı bir satır var (satır { $number }: { $name }); düzeltilene kadar hiçbir ajan sormadan başlatılamaz.
cli-node-policy-not-understood-line = node.policy_not_understood: ilke dosyasında bu makinenin anlamadığı bir satır var (satır { $number }); düzeltilene kadar hiçbir ajan sormadan başlatılamaz.
cli-version = Agora { $version }
cli-machines-none = Agora’nızda görünen makine yok.
cli-machines-none-old = Eski makine yok: her makine son 24 saatte görüldü.
cli-machine-line = { $id } · { $state ->
    [online] çevrimiçi
    [old] eski, son görülme { $seen }
   *[other] çevrimdışı, son görülme { $seen }
}
cli-machine-named = { $id } · "{ $name }" olarak gösteriliyor
cli-machine-cert-soon = { $id } · sertifikası { $date } tarihinde bitiyor{ $days ->
    [0] , bugün
    [1] , bir gün sonra
   *[other] , { $days } gün sonra
}. Bağlıyken kendini yeniler; yenilemezse o makinede "agora doctor" çalıştırın ya da yeniden katılın: burada "agora hub code", o makinede "agora node enroll".
cli-machine-cert-expired = { $id } · sertifikası { $date } tarihinde bitti, bu yüzden bağlanamıyor. Yeniden katılın: burada "agora hub code", o makinede "agora node enroll".
cli-machine-unknown = Agora { $id } adında bir makine göstermiyor.
cli-machines-question = Bu makineler unutulsun mu? Her pencereden kalkarlar; yeniden bağlanan geri gelir. [e/H]
cli-machines-question-refuse = Bu makineler unutulsun ve yeniden bağlanırlarsa reddedilsin mi? Her biri yeni bir katılım kodu ister. [e/H]
cli-machines-declined = Hiçbir şey unutulmadı.
cli-machines-not-asked = Hiçbir şey unutulmadı: bu terminal cevap veremiyor. Bir terminalde çalıştırın ya da --yes ekleyin.
cli-machines-hub-unreachable = Çalışan Agora'ya klasöründen ulaşılamadı ({ $reason }). Makineleri çalışan Agora unutur; "agora" ya da "agora hub run" ile başlatın.
cli-machine-forgotten = { $id } unutuldu.
cli-machine-not-forgotten = { $id } unutulamadı ({ $code }).
cli-machine-renamed = { $id } artık "{ $name }" olarak gösteriliyor. Kimliği { $id } olarak kalıyor.
cli-machine-name-cleared = { $id } yeniden ana makine adıyla gösteriliyor.
cli-machine-not-renamed = { $id } yeniden adlandırılamadı ({ $code }).
cli-folder-line = { $id } · { $path }
cli-folders-none = Agora’nızda henüz hiçbir makinenin klasörleri listelenmiyor.
cli-folder-unknown = Agora o makinede { $path } diye bir klasör bilmiyor. Bildiklerini "agora hub folders --machine KİMLİK" listeler.
cli-folders-question = Bu klasör unutulsun mu? Her pencerede bilinen klasörlerden çıkar; makinedeki dosyalara dokunulmaz ve makinesi bildirdiğinde yeniden listelenir. [e/H]
cli-folders-declined = Hiçbir şey unutulmadı.
cli-folders-not-asked = Hiçbir şey unutulmadı: bu terminal cevap veremiyor. Bir terminalde çalıştırın ya da --yes ekleyin.
cli-folders-hub-unreachable = Çalışan Agora'ya klasöründen ulaşılamadı ({ $reason }). Klasörleri çalışan Agora unutur; "agora" ya da "agora hub run" ile başlatın.
cli-folder-forgotten = { $id } üzerindeki { $path } unutuldu.
cli-folder-not-forgotten = { $id } üzerindeki { $path } unutulamadı ({ $code }). İçinde ajan çalışan bir klasör tutulur.

cli-metrics-token-created = Metrik anahtarı { $name }: { $token }  Yalnızca şimdi gösterilir. Yalnızca `/api/metrics` adresini okuyabilir (Agora'yı --metrics ile başlatın); `agora hub metrics-token revoke { $name }` onu sonlandırır.
cli-metrics-token-bad-name = Anahtar adı 1 ile 64 arasında harf, rakam, nokta, tire veya alt çizgiden oluşur.
cli-metrics-token-exists = { $name } adında bir metrik anahtarı zaten var. Önce onu iptal edin ya da başka bir ad seçin.
cli-metrics-token-none = Henüz metrik anahtarı yok. `agora hub metrics-token create AD` ile bir tane oluşturun.
cli-metrics-token-line = { $name } · oluşturuldu { $created } · son kullanım { $used } · bitiş { $expires }{ $state }
cli-metrics-token-never-used = hiç
cli-metrics-token-no-expiry = yok
cli-metrics-token-state-revoked = {" "}· iptal edildi
cli-metrics-token-state-expired = {" "}· süresi doldu
cli-metrics-token-revoked = { $name } metrik anahtarı iptal edildi. Bir sonraki kullanımda reddedilir.
cli-metrics-token-unknown = { $name } adında geçerli bir metrik anahtarı yok.
doctor-credential = { $detail } başlarken bu yerel hizmetten { $names } alır (saklanan bir sır, yoksa bu denetimi çalıştıran komutun ortamı; yerel hizmetin kendi ortamı farklı olabilir). Yalnızca adlar; bu denetim girişin çalışıp çalışmadığını bilmez.
doctor-credential-none-open = { $detail } için ayrı bir kimlik bilgisi saklanmıyor: bu makinede kendi tuttuğu girişi kullanır. "Giriş yapılmadı" derse onun için bir erişim belirteci oluşturun ve şunu çalıştırın: agora wing secret set { $name }; sonra yerel hizmetin politikasına "credentials.{ $detail } = { $name }" satırını ekleyin.
doctor-credential-none = { $detail } için kimlik bilgisi bulunamadı: yerel hizmetin ona verecek bir şeyi yok. "Giriş yapılmadı" derse (kısıtlı çalışan bir ajan Anahtar Zinciri'nde duran girişi göremez), onun için bir erişim belirteci oluşturun ve şunu çalıştırın: agora wing secret set { $name }; sonra yerel hizmetin politikasına "credentials.{ $detail } = { $name }" satırını ekleyin.
doctor-credential-unlisted = Bu yerel hizmette { $names } için bir değer var, ama politikada { $detail } türünün onu almasına izin veren "credentials.{ $detail }" satırı yok; bu yüzden geçirilmez. Başka ajanlar da onu hiç almaz.
doctor-credential-refused = Politika { $detail } için { $names } adlarını listeliyor, ama türün tanımı bunları bildirmiyor: geçirilmezler.
doctor-holder-refused = Bu makinenin ajan koruyucusu ({ $pid } numaralı süreç) bağlantı protokolünün { $version }. sürümünü kullanıyor; bu Agora o sürümü artık kabul etmediği için onu kullanmıyor. Koruyucu ve { $detail ->
    [one] tuttuğu 1 ajan
   *[other] tuttuğu { $detail } ajan
} çalışmaya devam eder, ama Agora onları artık görmez. { $beside ->
    [yes] Bundan sonra başlattığınız ajanlar yeni bir koruyucuya girer. Agora'nın göremediği ajanları sonlandırmak için, bu makinedeki bütün ajanları durdurabileceğiniz bir zamanda "agora down --agents", sonra "agora" komutunu çalıştırın.
   *[no] Koruyucu bitene kadar yeni ajanlar da koruyucusuz çalışır (yerel hizmet yeniden başlarsa çalışır halde tutulmaz, sürdürülür). Durdurabileceğiniz bir zamanda "agora down --agents", sonra "agora" komutunu çalıştırın.
}
doctor-holder-no-tokens = { $beside ->
    [yes] Burada çalışan bir ajan koruyucusu ({ $pid } numaralı süreç) bu Agora'dan eski: bağlantı protokolünün { $detail }. sürümünü kullanıyor. Koruduğu ajanlar çalışmaya devam eder, ama Agora burada yeniden başlarken çalışır durumda olanlar sonrasında kendi durumlarını bildiremez ve WrongStack ajanları mesaj için uyandırılamaz. Bir şey yapmanız gerekmez: bundan sonra başlattığınız ajanlar yeni bir koruyucuya girer, bu da son ajanıyla birlikte kendiliğinden biter. Bir ajanı yeni koruyucuya geçirmek için onu boştayken yeniden başlatın.
   *[no] Bu makinenin ajan koruyucusu ({ $pid } numaralı süreç) bu Agora'dan eski: bağlantı protokolünün { $detail }. sürümünü kullanıyor. Koruduğu ajanlar çalışmaya devam eder, ama Agora burada yeniden başlarken çalışır durumda olanlar sonrasında kendi durumlarını bildiremez ve WrongStack ajanları mesaj için uyandırılamaz. Bu, şimdi başlatacağınız ajanlar için de geçerlidir. Koruyucuyu değiştirmek için "agora down --agents", sonra "agora" komutunu çalıştırın. Bu, bu makinedeki bütün ajanları sonlandırır; onları durdurabileceğiniz bir zamanda yapın.
}
doctor-holder-link-legacy = Ajan koruyucusu ({ $pid } numaralı süreç) bu Agora'dan eski: bağlantı protokolünün { $detail }. sürümünü kullanıyor. Koruduğu ajanlar çalışmaya devam eder. { $beside ->
    [yes] Bundan sonra başlattığınız ajanlar yeni bir koruyucuya girer, bu da son ajanıyla birlikte kendiliğinden biter. Bir ajanı yeni koruyucuya geçirmek için onu boştayken yeniden başlatın.
   *[no] Onlara güncel bir koruyucu vermek için, durdurabileceğiniz bir zamanda "agora down --agents", sonra "agora" komutunu çalıştırın.
}
doctor-agent-list = Agora ile gelen imzalı kurulabilir ajan listesi { $detail ->
    [one] 1 gün daha
   *[other] { $detail } gün daha
} geçerli.
doctor-agent-list-expiring = Agora ile gelen imzalı kurulabilir ajan listesinin süresi { $detail ->
    [one] 1 gün
   *[other] { $detail } gün
} içinde doluyor. Daha yeni bir liste için Agora'yı güncelleyin (`agora update`); süresi dolunca `agora agent install` bu listeden hiçbir şey sunmaz.
doctor-agent-list-expired = Agora ile gelen imzalı kurulabilir ajan listesinin süresi doldu, bu yüzden `agora agent install` bu listeden hiçbir şey sunmuyor. Daha yeni bir liste için Agora'yı güncelleyin (`agora update`).
doctor-agent-list-refused = Agora ile gelen imzalı kurulabilir ajan listesi kullanılamıyor ({ $detail }), bu yüzden `agora agent install` bu listeden hiçbir şey sunmuyor. Agora'nın klasöründeki `release-key` dosyasını değiştirdiyseniz geri koyun; değiştirmediyseniz yeni bir liste için Agora'yı güncelleyin (`agora update`).
doctor-agent-list-record = Agora ile gelen imzalı kurulabilir ajan listesi kullanılmıyor ({ $detail }): bu makinenin kabul ettiği en yeni listenin kaydı, { $path }, ondan ileride ya da okunamıyor. Bunu beklemiyorsanız önce o dosyayı neyin değiştirdiğini bulun. Baştan başlamak için { $path } dosyasını silip `agora update` çalıştırın: o zaman aldığı liste ilk liste olarak kabul edilir.
doctor-rules-list = Agora'nın ajan ekranlarını okuma kurallarının imzalı güncellemesi kullanılıyor ve { $detail ->
    [one] 1 gün daha
   *[other] { $detail } gün daha
} geçerli.
doctor-rules-list-none = Agora'nın ajan ekranlarını okuma kurallarının güncellemeleri açık (`manifests.updates = on`), ama henüz hiçbiri saklanmadı, bu yüzden yerleşik kurallar kullanılıyor.
doctor-rules-list-expired = Agora'nın ajan ekranlarını okuma kurallarının imzalı güncellemesinin süresi doldu, bu yüzden yerleşik kurallar kullanılıyor. Daha yenisi için Agora'yı güncelleyin (`agora update`).
doctor-rules-list-refused = Agora'nın ajan ekranlarını okuma kurallarının imzalı güncellemesi kullanılamıyor ({ $detail }), bu yüzden yerleşik kurallar kullanılıyor. Agora'nın klasöründeki `release-key` dosyasını değiştirdiyseniz geri koyun; değiştirmediyseniz yenisi için Agora'yı güncelleyin (`agora update`).
doctor-rules-list-record = Agora'nın ajan ekranlarını okuma kurallarının imzalı güncellemesi kullanılmıyor ({ $detail }): bu makinenin kabul ettiği en yenisinin kaydı, { $path }, ondan ileride ya da okunamıyor. Bunu beklemiyorsanız önce o dosyayı neyin değiştirdiğini bulun. Baştan başlamak için { $path } dosyasını silip `agora update` çalıştırın.
doctor-rules-list-entry = Agora'nın ajan ekranlarını okuma kurallarının imzalı güncellemesinde { $detail } için bu programın kullanamadığı kurallar var ({ $code }), bu yüzden { $detail } yerleşik kurallarını koruyor.
doctor-credential-environment = { $detail }, { $names } değerini özel bir boru yerine ortamında alır: bu makinenin ajan tanımları klasöründeki bir { $detail } tanımı, sürümle birlikte gelen tanımın yerine kullanılıyor ve bir boru okuduğunu söylemiyor. Bu kullanıcının diğer programları bir ortamı okuyabilir: o dosyayı kaldırın ya da credential_fd_env satırını ekleyin, değer yine boruyla geçsin.
doctor-credential-one-pipe = Bu makinenin politika dosyası, { $detail } için özel borudan okunacak birden fazla oturum açma değeri listeliyor. Ajan yalnızca birini alır; birkaç değer olduğunda { $detail } hangisini kullanıyorsa o seçilir. { $name } boruyla iletilir, { $names } ise hiçbir yere konmaz. Başka bir değer vermek için { $name } değerini "credentials.{ $detail }" satırından çıkarın.
doctor-credential-malformed =Politikadaki "credentials.{ $detail }" satırı bozuk (virgülle ayrılmış düz adlar, değer yok): { $detail } türüne hiçbir şey geçirilmez.
cli-account-none = Bu makinede henüz ajan hesabı yok.
cli-account-line = { $id }  { $kind }  { $label }{ $chosen ->
        [yes] {"  "}({ $kind } için kullanılıyor)
       *[other] {""}
    }
cli-account-added = { $kind } için { $id } hesabı, bu makinede kendi klasörüyle oluşturuldu. agora wing account login { $id } ile giriş yapın, sonra agora wing account use { $kind } { $id } ile seçin.
cli-account-chosen = Bu makinedeki { $kind } ajanları artık { $id } hesabıyla başlar. Çalışmakta olan ajanlar başladıkları gibi kalır.
cli-account-default = Bu makinedeki { $kind } ajanları artık yine olağan ayarlarıyla başlar. Çalışmakta olan ajanlar başladıkları gibi kalır.
cli-account-trusted = { $id } hesabı ({ $kind }) artık öncekinden gevşek kısıtlanmış ya da hiç kısıtlanmamış bir ajanla yeniden kullanılabilir. Kısıtlı bir ajan klasörüne, böyle bir ajanın uyacağı ayarlar, kancalar ya da eklentiler yazmış olabilir: bunu yalnızca onlara güveniyorsanız yapın.
cli-account-removed = { $id } hesabı ve klasörü silindi. Sağlayıcıdaki oturumu iptal edilmedi; bunu sağlayıcı üzerinden yapın.
cli-account-status = { $id } hesabı: { $status ->
        [ready] giriş yapılmış.
        [needs_login] giriş yapılmamış. agora wing account login { $id } çalıştırın.
        [unknown] denetlenemedi (denetimi zamanında yanıt vermedi ya da başlamadı).
       *[unavailable] bu ajan türü için hesabı denetlemenin bir yolu yok.
    }
cli-account-remove-needs-node = Bu makinenin yerel hizmeti yanıt vermiyor, bu yüzden hesabı hâlâ bir ajanın kullanıp kullanmadığını söyleyemiyor. Yerel hizmeti başlatın (agora) ve yeniden deneyin.
cli-account-agent-uses = { $agent } ajanı ({ $kind }) o hesapla başladı ve bu makinede çalışıyor ya da devam ettirilmeyi bekliyor. Önce onu durdurun ya da kapatın.
cli-account-kind-running = Bu makinede çalışan ya da devam ettirilmeyi bekleyen bir { $kind } ajanı var ve o hesabı kullanıyor olabilir. Önce { $kind } ajanlarını durdurun ya da kapatın.
cli-account-invalid = Bu kullanılabilir bir ajan türü ya da etiket değil: tür tek bir sözcüktür (harf, rakam, - _ .), etiket en fazla 64 karakterlik tek bir satırdır.
cli-account-not-found = Burada böyle bir hesap yok (ya da o tür için değil). agora wing account list hesapları gösterir.
cli-account-too-many = Bu makinede zaten 64 hesap var. Önce birini silin.
cli-account-in-use = Bu ajan türü başlatıldığında bu hesap kullanılıyor. Önce başka birini ya da hiçbirini seçin (agora wing account use TÜR default), sonra silin.
cli-account-failed = Hesaplar burada okunamadı ya da yazılamadı. Yerel hizmetin veri klasörünün size ait ve yazılabilir olduğunu denetleyin.
cli-account-held = O hesabın klasörü kullanılıyor ya da burada değiştirilemiyor, bu yüzden hiçbir şey silinmedi. İçindeki bir dosyayı açık tutan programları kapatıp yeniden deneyin.
cli-account-left = Hesap silindi, ancak bazı dosyaları silinemedi. Yerel hizmet her başladığında yeniden dener; klasör durduğu sürece agora doctor onu gösterir.
cli-account-no-isolation = { $kind } bu makinede bir hesabın ayarlarını ayrı tutamıyor (tanımı bir klasör değişkeni belirtmiyor), bu yüzden onun için hesap oluşturulamaz ve kullanılamaz.
cli-account-missing = { $id } hesabının klasörü yok. Hesabı silin ya da yeni bir tane oluşturun.
cli-account-no-login = { $kind } tanımında bir giriş komutu yok. Ajanı bu hesapla başlatın ve orada giriş yapın.
cli-account-login-failed = { $kind } girişi tamamlanmadı. Başka hiçbir şey değişmedi.
cli-secret-prompt = { $name } değeri (gösterilmez):
cli-secret-set = { $name } bu makinede saklandı. Değer burada kalır: Agora'ya asla gönderilmez. Bir ajan türünün onu almasını istiyorsanız yerel hizmetin politikasına "credentials.TUR = { $name }" satırını ekleyin ve yerel hizmeti yeniden başlatın.
cli-secret-removed = { $name } silindi.
cli-secret-not-found = Burada { $name } adlı bir sır saklı değil.
cli-secret-none = Bu makinede saklı bir sır yok.
cli-secret-unreadable = Saklı sırların klasörü okunamıyor, bu yüzden adları gösterilemiyor: { $folder }. Klasörün sizin olduğunu ve onu açabildiğinizi denetleyin. O zamana kadar ona erişebilecek bir ajan başlatılmaz.
cli-secret-name = { $name }
cli-secret-bad-name = Bu ad kullanılamaz: yalnızca harf, rakam ve alt çizgi kullanın, rakamla başlamasın ve sistemin ya da Agora'nın kullandığı bir ad olmasın.
cli-secret-bad-value = Değer en çok 8192 baytlık tek bir satır olmalı, denetim karakteri içermemeli. Hiçbir şey saklanmadı.
cli-secret-failed = Sır burada saklanamadı veya okunamadı. Yerel hizmetin veri klasörünün sizin olduğunu ve yazılabildiğini denetleyin.
cli-history-purged = Bu makinenin ajanları için tuttuğu sohbet geçmişi silindi.
cli-history-purge-failed = Sohbet geçmişi silinemedi. Yerel hizmetin veri klasörünün size ait ve yazılabilir olduğunu kontrol edin.
cli-secret-name-collides = Adı yalnızca büyük/küçük harfle farklı olan bir sır zaten saklı. O adı aynen kullanın ya da önce onu silin.

# ADR-0065: hub'da `agora pair`, yeni makinede `agora join`.
pair-no-hub = { $dir } klasöründen çalışan bir Agora yok. `agora` (ya da `agora hub run`) ile başlatın, sonra bunu Agora'yı çalıştıran makinede yeniden çalıştırın.
pair-hub-unreachable = Agora yanıt vermedi ({ $reason }). Çalışıyor mu? `agora` ya da `agora hub run` ile başlatın.
pair-minutes-usage = --minutes 1 ile { $max } arasında bir sayı alır.
pair-opened = Agora'nız { $minutes } dakika boyunca yeni makinelere açık.
pair-open-next = Yeni makinede `agora join { $address }` çalıştırın. Yeni makine bir sayı gösterir, bu ekran da bir sayı gösterir: yalnızca aynıysa onaylayın.
pair-open-also = Bu adres yeni makineden bu bilgisayara ulaşmıyorsa Agora şu adreslerde de yanıt verir: { $addresses }.
pair-open-next-name = Bu ad yeni makineden bu bilgisayara ulaşıyorsa orada `agora join { $address }` çalıştırın. Agora'nın sertifikası bu adı içerir; adın nereye ulaştığına ağınız karar verir. Yeni makine bir sayı gösterir, bu ekran da bir sayı gösterir: yalnızca aynıysa onaylayın.
pair-open-names = Şu adlar Agora'nın sertifikasında var ve ağınız onları bu bilgisayara çözümlüyorsa Agora'ya ulaşabilir: { $names }.
pair-open-next-elsewhere = Bu adres yeni makineden bu bilgisayara ulaşıyorsa orada `agora join { $address }` çalıştırın. Agora'nın sertifikası bu adresi içerir ama adres şu anda bu bilgisayarın hiçbir ağ arayüzünde yok. Eski bir adres ya da ağınız üzerinden buraya ulaşan bir adres olabilir. Yeni makine bir sayı gösterir, bu ekran da bir sayı gösterir: yalnızca aynıysa onaylayın.
pair-open-elsewhere = Agora'nın sertifikası, şu an bu bilgisayarın arayüzlerinde olmayan şu adresleri de içerir: { $addresses }. Bunlar eski bir adres olabilir ya da ağınız üzerinden buraya ulaşabilir.
pair-open-local-only = Bu Agora yalnızca bu bilgisayarda dinliyor ({ $listen }), bu yüzden başka bir makine ona ulaşamaz. Diğer makinelerinizin katılabilmesi için bu bilgisayarın ağınızdaki adresinde dinlemesini sağlayın: `agora --listen { $lan }` çalıştırın, sonra `agora down` ve `agora` (`agora hub run` ile başlattığınız bir Agora da aynı `--listen` seçeneğini alır), ardından yeniden `agora pair open`. `0.0.0.0:{ $port }` ise bu bilgisayarın her IPv4 arayüzünde dinler, varsa genel (public) bir arayüzde de: ona ulaşabilen herkes bağlanmayı deneyebilir (yeni bir makine yine de sizin onayınıza ve sayıya ihtiyaç duyar).
pair-open-local-only-several = Bu Agora yalnızca bu bilgisayarda dinliyor ({ $listen }), bu yüzden başka bir makine ona ulaşamaz. Diğer makinelerinizin katılabilmesi için bu bilgisayarın, onların bulunduğu ağdaki adresinde dinlemesini sağlayın. Bu bilgisayarın birkaç adresi var: { $lans }. O ağdaki adresle `agora --listen ADRES:{ $port }` çalıştırın, sonra `agora down` ve `agora` (`agora hub run` ile başlattığınız bir Agora da aynı `--listen` seçeneğini alır), ardından yeniden `agora pair open`. `0.0.0.0:{ $port }` ise bu bilgisayarın her IPv4 arayüzünde dinler, varsa genel (public) bir arayüzde de: ona ulaşabilen herkes bağlanmayı deneyebilir (yeni bir makine yine de sizin onayınıza ve sayıya ihtiyaç duyar).
pair-open-local-only-no-lan = Bu Agora yalnızca bu bilgisayarda dinliyor ({ $listen }), bu yüzden başka bir makine ona ulaşamaz. Diğer makinelerinizin katılabilmesi için bu bilgisayarın ağınızdaki adresinde (ADRES) dinlemesini sağlayın: `agora --listen ADRES:{ $port }` çalıştırın, sonra `agora down` ve `agora` (`agora hub run` ile başlattığınız bir Agora da aynı `--listen` seçeneğini alır), ardından yeniden `agora pair open`. `0.0.0.0:{ $port }` ise bu bilgisayarın her IPv4 arayüzünde dinler, varsa genel (public) bir arayüzde de: ona ulaşabilen herkes bağlanmayı deneyebilir (yeni bir makine yine de sizin onayınıza ve sayıya ihtiyaç duyar).
pair-open-local-join = Bu bilgisayardaki başka bir Agora şimdi katılabilir: orada `agora join { $address }` çalıştırın. O bir sayı gösterir, bu ekran da bir sayı gösterir: yalnızca aynıysa onaylayın.
pair-open-no-address = Agora'nın sertifikasında başka bir makinenin bağlanabileceği bir adres yok. `agora --listen ADRES:PORT` ile ayarlanan adresi kontrol edin. Hizmeti `agora hub run` ile başlatıyorsanız bu komuta `--name ADRES` ekleyin. Yeniden başlattıktan sonra `agora pair open` komutunu tekrar çalıştırın.
pair-open-waiting = Bir makine bekleniyor. Ctrl+C ile çıkabilirsiniz: Agora, süresi dolana ya da `agora pair close` çalıştırana kadar açık kalır.
pair-status-open = Yeni makinelere açık. { $minutes } dakika sonra kapanır.
pair-status-closed = Yeni makinelere kapalı. Birinin katılması için `agora pair open` çalıştırın.
pair-status-waiting = { $count ->
    [one] Bir makine yanıtınızı bekliyor.
   *[other] { $count } makine yanıtınızı bekliyor.
}
pair-closed-now = Agora'nız yeni makinelere kapalı.
pair-closed-after = Agora'nız yeni makinelere yeniden kapalı. Yeni bir makine eklemek için `agora pair open` çalıştırın.
pair-reopened-elsewhere = Agora'nız başka bir yerde yeni makinelere yeniden açıldı ({ $minutes } dakika sonra kapanır), bu yüzden bu ekran onu açık bırakıyor. Kapatmak için `agora pair close` çalıştırın.
pair-status-unknown = Agora'nızın yeni makinelere hâlâ açık olup olmadığı anlaşılamadı ({ $reason }), bu yüzden buradan hiçbir şey kapatılmadı. Görmek için `agora pair status`, kapatmak için `agora pair close` çalıştırın.
pair-time-up = Verdiğiniz süre doldu. Agora'nız yeni makinelere kapalı.
pair-needs-terminal = Bir makineyi onaylamak için bir terminalin başında olmanız gerekir: `agora pair open` yanıtınızı yalnızca klavyeden okur, hiçbir zaman bir boru hattından ya da betikten değil. Bir terminal penceresinde çalıştırın. Hiçbir şey açılmadı.
pair-too-fast = Tuşa çok erken bastığınız için yanıt kabul edilmedi. Soruyu okuyup yeniden yanıtlayın.
pair-input-ended = Buradan yanıt yazılamıyor, bu yüzden Agora süresi boyunca açık kalır; katılmak isteyen makine bir pencerede sizi bekler, ya da `agora pair close` çalıştırın.
pair-card = Yeni makine "{ $name }" ({ $os }, { $address }) katılmak istiyor. Sayı { $number }.
pair-card-ask = O makinedeki sayı aynı mı? Onaylansın mı? [e/H]
pair-card-ended = "{ $name }" artık istemiyor (vazgeçti, süresi doldu ya da Agora'nız yeni makinelere kapatıldı), yanıtlanacak bir şey kalmadı.
pair-card-approved-elsewhere = Bir pencerede yanıtlandı: "{ $name }" onaylandı ve katılıyor.
pair-card-denied-elsewhere = Bir pencerede yanıtlandı: "{ $name }" reddedildi. O makineye hiçbir şey verilmedi.
pair-card-next = ---- Son istek burada yanıtınız olmadan bitti. Şimdi başka bir makine istiyor: yanıtlamadan önce adını ve sayısını okuyun. ----
pair-next-too-fast = Bu tuş yeni isteği okuyabileceğiniz süreden önce geldi, bu yüzden ondan önce yazılan her şeyle birlikte yok sayıldı. İki saniye bekleyin, yukarıdaki ada ve sayıya bakın, sonra yanıtlayın.
pair-approved = Onaylandı. "{ $name }" katılıyor.
pair-denied-now = Reddedildi. O makineye hiçbir şey verilmedi.
pair-replace-ask = "{ $name }" adlı bir makine zaten katılmış. Yenisiyle değiştirilsin mi? Eskisi erişimini kaybeder. [e/H]
pair-left-waiting = Değiştirilmedi. İstek, süresi dolana kadar Agora'da açık kalır.

join-help = Başka bir makinede çalışan bir Agora'ya katılmak için o makinede `agora pair open`, sonra burada `agora join` çalıştırın: Agora'yı kendisi bulur. Bulamazsa Agora'nın adresini verin: `agora join 192.168.1.20:7443`.
join-looking = Yeni makinelere açık bir Agora aranıyor...
join-found-ask = "{ $name }" adlı Agora { $address } adresinde bulundu. Parmak izi { $fingerprint }. Bunu Agora'da `agora pair open` komutunun gösterdiğiyle karşılaştırın: tam olarak aynı değilse hayır deyin. Aynı mı?  [e/H]
pair-fingerprint = Bu Agora'nın parmak izi { $fingerprint }. Bu Agora'yı kendiliğinden bulan bir makine bunu gösterir ve kişiden karşılaştırmasını ister.
join-search-refused-macos = Bu Mac, `agora`nın yerel ağda Agora aramasına izin vermedi (macOS her aramaya "yol yok" diye cevap veriyor). Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da `agora`ya izin verin, sonra `agora join` komutunu yeniden çalıştırın. Ya da Agora'nın adresini verin: `agora join 192.168.1.20:7443`.
join-search-refused = Bu makine Agora aramasını yerel ağa göndermeyi reddetti (bir güvenlik duvarı ya da sistem kuralı). `agora`nın yerel ağa göndermesine izin verin, sonra `agora join` komutunu yeniden çalıştırın. Ya da Agora'nın adresini verin: `agora join 192.168.1.20:7443`.
join-none-found = Yeni makinelere açık hiçbir Agora yanıt vermedi. Agora'yı çalıştıran makinede `agora pair open` çalıştırın (bir Agora yalnızca açıkken bulunabilir), sonra burada `agora join` komutunu yeniden çalıştırın. Ya da adresini verin: `agora join 192.168.1.20:7443`. Bazı ağlar bu tür aramayı taşımaz; adres her zaman çalışır.
join-found-list-head = Yeni makinelere açık birden çok Agora var. Bu parmak izlerini, kastettiğiniz Agora'da `agora pair open` komutunun gösterdiğiyle karşılaştırın:
join-found-item = { $n }) "{ $name }", adresi { $address }, parmak izi { $fingerprint }
join-which = Hangisinin parmak izi aynı? Numarasını yazın (1 ile { $count } arası) ya da durmak için Enter'a basın:
join-found-note = Aramak yalnızca bir adres bulmanın yoluydu. Bu makine yalnızca sertifika otoritesinin parmak izi onayladığınızla aynı olan bir Agora'ya katılır; aşağıdaki numara da onaylamadan önce Agora'nın ekranındakiyle aynı olmalı.
join-nothing-chosen = Hiçbir şey seçilmedi. Hiçbir şey kaydedilmedi.
join-connecting = { $address } adresine bağlanılıyor...
join-number = Sayı { $number }. Bu makineyi Agora'da onaylayın: Agora aynı sayıyı gösterir. Sahibinin onayı bekleniyor...
join-done = Katıldı. Bu makine "{ $id }" adıyla kayıtlı. Agora'nın sertifika yetkilisinin (CA) parmak izi (SHA-256) { $fingerprint }; sahibi `agora hub fingerprint` ile karşılaştırabilir.
join-start = Bu makineyi `agora` ile başlatın; Agora'ya kendiliğinden bağlanır.
join-start-asks = Bu makineyi `agora` ile başlatın; Agora'ya kendiliğinden bağlanır. İlk seferinde, oturum açtığınızda başlasın mı diye sorar; böylece bu makine yeniden başlatmadan sonra geri gelir.
join-restart = Agora bu makinede zaten çalışıyor. Yeni bağlantıyı kullanmak için burada önce `agora down`, ardından `agora` çalıştırın.
join-already = Bu makine zaten bir Agora'ya katılmış ({ $dir } klasörüne bakın). Başkasına katılmak için `agora join ADRES --replace` çalıştırın.
join-kept-newer = Bu makine onay beklerken aynı Agora'ya aynı adla ("{ $id }") yeniden kaydedildi. O daha yeni sertifika korunuyor: bu katılımın aldığı artık geçerli değil. Hiçbir şey değiştirilmedi.
join-kept-unsure = Bu makine onay beklerken aynı Agora'ya aynı adla ("{ $id }") bu katılımla aynı saniyede yeniden kaydedildi. Agora'nın hangi sertifikayı tuttuğu anlaşılamıyor; bu yüzden mevcut bağlantı korunuyor ve hiçbir şey değiştirilmedi. Bu makine bağlanmazsa katılımı --replace ile yeniden çalıştırın.
join-bad-address = Bu makinenin kullanabileceği bir adres değil. Agora'nın adresini 192.168.1.20:7443 ya da hub.example gibi verin.
join-no-key = Bu makine anahtarını üretemedi.
join-pair-expired = Onay süresi doldu. Eşleştirme kapandıysa sahibinden `agora pair open` çalıştırmasını isteyin. `agora join` komutunu tekrarlayıp yeni numaraları karşılaştırın.
join-unreachable = { $address } adresindeki Agora'ya ulaşılamadı ({ $reason }). Adresi kontrol edin ve o makinede `agora status` çalıştırın. Hiçbir şey kaydedilmedi.
join-dial-refused-macos = { $address } adresindeki Agora'ya ulaşılamadı: macOS "{ $reason }" diye cevap verdi. Agora'nın makinesi açıksa ve Agora çalışıyorsa bu Mac, `agora`nın yerel ağa ulaşmasına izin vermemiş: Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da `agora`ya izin verin, sonra `agora join` komutunu yeniden çalıştırın. Hiçbir şey kaydedilmedi.
join-dial-refused = Bu makine { $address } adresindeki Agora'ya bağlantıyı reddetti ({ $reason }): bir güvenlik duvarı kuralı ya da sistem kuralı. `agora`nın oraya bağlanmasına izin verin, sonra `agora join` komutunu yeniden çalıştırın. Hiçbir şey kaydedilmedi.
join-tls13-required = { $address } adresindeki Agora yalnızca eski türden güvenli bağlantı sunuyor, bu yüzden bu makine ona katılmaz. Hiçbir şey kaydedilmedi.
join-tls-failed = { $address } adresiyle güvenli bağlantı kurulamadı ({ $reason }). Hiçbir şey kaydedilmedi.
join-timeout-answer = Agora zamanında yanıt vermedi. Hiçbir şey kaydedilmedi.
join-timeout-decision = Kimse bu makineyi zamanında onaylamadı. Hiçbir şey kaydedilmedi. Sahibinden `agora pair open` çalıştırmasını isteyip yeniden deneyin.
join-denied = Sahibi hayır dedi. Hiçbir şey kaydedilmedi.
join-closed = Agora yanıt vermeden konuşmayı bitirdi. Hiçbir şey kaydedilmedi.
join-unexpected = Agora, bu makinenin kabul etmediği bir biçimde yanıt verdi. Hiçbir şey kaydedilmedi.
join-name-hint = Agora'nın sertifikası yazdığınız adresi içermeli. Sahibinden Agora'yı `--name { $name }` ile başlatmasını isteyin.
join-certificate-invalid = Agora'nın gönderdiği doğrulanamadı ({ $what }). Hiçbir şey kaydedilmedi.
join-store-failed = Sonuç kaydedilemedi: { $reason }. Bunu giderip yeniden katılın: sahibinin bu makineyi bir kez daha onaylaması gerekir.
join-settings-unsaved = Bu makinenin ayarları kaydedilemedi. Kurmak için `agora` çalıştırın.
frontdoor-join-address = Agora'nın adresi (192.168.1.20:7443 gibi; yoksa Enter):

# ADR-0067 rung 3: hub'a bu makinenin dışından ulaşmak (`agora remote`).
remote-password_required = Ekran parolası olmadan dışarıdan erişim açılmaz. Önce `agora password set` ile bir parola belirleyin, sonra bunu yeniden çalıştırın.
remote-password_in_use = Ekran parolası bu makinenin dışından gelen bir erişimi koruyor, bu yüzden kalır. Önce `agora remote off` ile o erişimi kapatın (Agora herkese açık bir adreste dinliyorsa yerel bir adreste başlatın), sonra parolayı silin.
remote-tailscale_missing = Bu makinede Tailscale kurulu değil (`tailscale` komutu yok). tailscale.com'dan kurun, `tailscale up` ile oturum açın, sonra bunu yeniden çalıştırın.
remote-tailscale_logged_out = Tailscale kurulu ama bu makine tailnet'inizde oturum açmamış. `tailscale up` çalıştırın, sonra bunu yeniden çalıştırın.
remote-tailscale_timeout = Tailscale zamanında yanıt vermedi. Tailnet'iniz için HTTPS'e izin vermenizi isteyen bir bağlantı yazdıysa onu bir kez açın, sonra bunu yeniden çalıştırın.
remote-tailscale_unreadable = Tailscale'in yanıtı kullanılamadı ({ $reason }). Yukarıda yazılanlar dışında hiçbir şey değiştirilmedi. `tailscale status` komutunun çalıştığını ve tailnet'inizde MagicDNS'in açık olduğunu denetleyin.
remote-tailscale_not_operator = Tailscale `tailscale serve` ayarını yalnızca root'un veya operatörünün değiştirmesine izin veriyor ve bu kullanıcı ikisi de değil. Bir kez `sudo tailscale set --operator={ $user }` çalıştırın, sonra bu komutu yeniden çalıştırın. Yukarıda yazılanlar dışında hiçbir şey değiştirilmedi.
remote-serve_port_in_use = Tailscale zaten { $port } numaralı HTTPS portunda sizin bir şeyinizi sunuyor, Agora ona dokunmaz. `--port N` ile başka bir port seçin.
remote-names-added = Agora'nın sertifikası artık bu makineyi tailnet'inizde şu adlarla anıyor: { $names }. Çalışan Agora bunları birkaç saniye içinde alır; durmuş bir Agora başlarken alır.
remote-serve-on = Tailnet'inizdeki bir telefondan veya dizüstünden Agora'yı { $url } adresinde açın (bir kod ve ekran parolasıyla oturum açın).
remote-tailscale-loopback-hint = Agora yalnızca bu makinede dinliyor, bu yüzden diğer tailnet makineleri ona henüz ulaşamaz. Bunu `--serve` ile yeniden çalıştırın veya Agora'yı `--listen 0.0.0.0:7443` ile başlatın.
remote-password-reminder = Ekran parolası başka makinelerden gelen her giriş için açık. `agora remote off` bunu yeniden kapatır.
remote-status-listen = Agora { $addr } adresinde dinliyor.
remote-status-not-running = Burada çalışan bir Agora bulunamadı ({ $dir } içinde adres yok).
remote-status-this-machine = Bu makine: erişilebilir.
remote-status-lan = Yerel ağ: { $on ->
        [yes] erişilebilir
       *[no] erişilemez
    }.
remote-status-tailnet = Tailscale: { $on ->
        [yes] erişilebilir
       *[no] erişilemez
    }.
remote-status-names = Agora'nın sertifikasında bunun için yazılı adlar: { $names }.
remote-status-serve = Tailscale serve: { $url }
remote-status-public = Herkese açık internet: { $on ->
        [yes] erişilebilir
       *[no] erişilemez
    }.
remote-status-password-set = Ekran parolası: ayarlı.
remote-status-password-not-set = Ekran parolası: ayarlı değil.
remote-status-no-password = Bu makinenin dışından bir erişim açık ve ekran parolası ayarlı değil. Hemen `agora password set` ile bir parola belirleyin veya erişimi `agora remote off` ile kapatın.
remote-public-warning = { $cause ->
        [funnel] Tailscale Funnel açık, yani bu makinenin bir şeyi tüm internetten erişilebilir. Onu yalnızca ekran parolası ve giriş kodu korur. Bilerek açmadıysanız `tailscale funnel reset` ile kapatın.
       *[listen] Agora herkese açık bir adreste dinliyor. Onu yalnızca ekran parolası ve yeni bir makinede denetlediğiniz sertifika korur; düz bir adres başka koruma vermez. Daha güvenli yol Tailscale: `agora remote tailscale --serve`.
    }
remote-off-names = Tailnet adları Agora'nın listesinden çıktı; sertifika Agora'nın bir sonraki başlangıcında bunları bırakır.
remote-off-serve = { $port } numaralı HTTPS portundaki Tailscale serve kuralı kaldırıldı. Diğer serve kurallarınıza dokunulmadı.
remote-off-serve-gone = Agora'nın eklediği Tailscale serve kuralı zaten yok.
remote-off-serve-damaged = Agora'nın eklediği Tailscale serve kuralının kaydı okunamadı, bu yüzden kayıt silindi. `tailscale serve status` çalıştırın; kural hâlâ duruyorsa kendiniz kaldırın.
remote-off-serve-foreign = { $port } numaralı HTTPS portundaki kural artık Agora'nın eklediği değil, bu yüzden olduğu gibi bırakıldı.
remote-off-nothing = Agora bu makinenin dışından hiçbir erişimi açmadı.
frontdoor-listen-saved = { $addr } kaydedildi.
frontdoor-listen-restart = Agora'nızın { $addr } adresini kullanması için önce `agora down`, sonra `agora` çalıştırın.
frontdoor-listen-check = `agora status` çıktısında Agora'nız hâlâ eski adresi kullanıyorsa { $addr } adresine geçmek için önce `agora down`, sonra `agora` çalıştırın.
frontdoor-home-file = { $path } bir dosya. `AGORA_HOME` için yazabildiğiniz bir klasör seçip `agora` komutunu yeniden çalıştırın.
doctor-remote-password-set = Bu makinenin dışından bir erişim açık ve bir ekran parolası onu koruyor.
doctor-remote-password-missing = Bu makinenin dışından bir erişim açık ve ekran parolası ayarlı değil. Hemen `agora password set` çalıştırın veya `agora remote off`.
doctor-remote-password-missing-tailnet = Agora Tailscale üzerinden erişilebilir ve ekran parolası ayarlı değil. `agora password set` çalıştırın.
doctor-remote-public-listen = Agora herkese açık bir adreste dinliyor: onu yalnızca ekran parolası ve sertifika parmak izi korur. Tailscale'i (`agora remote tailscale --serve`) ve yerel bir adreste dinlemeyi tercih edin.
doctor-remote-tailnet = Tailscale çalışıyor; bu makine tailnet'inizde { $name } adıyla kayıtlı.
doctor-remote-tailnet-unreachable = Tailscale buradan erişilemiyor ({ $reason }), bu yüzden tailnet adresi çalışmaz. `tailscale status` komutuna bakın.
doctor-remote-names-missing = Agora'nın sertifikası { $names } adlarını henüz içermiyor. Agora'yı yeniden başlatın veya `agora remote tailscale` az önce çalıştırıldıysa birkaç saniye bekleyin.
remote-password_in_use_listen = Agora herkese açık bir adreste dinliyor ve ekran parolası onu koruyor, bu yüzden kalır. Agora'yı durdurun (`agora down`), yerel bir adreste başlatın (`agora --listen 127.0.0.1:7443`), sonra parolayı silin.
remote-hub_not_running = Agora { $dir } içinde çalışan bir Agora'nın adresini bulamadı. Agora'yı `agora` ile başlatın, sonra bunu yeniden çalıştırın.
remote-status-public-funnel = Herkese açık internet: Tailscale Funnel üzerinden erişilebilir.
doctor-remote-funnel = Bu makine için Tailscale Funnel açık, yani bir şey tüm internetten erişilebilir. Onu yalnızca ekran parolası ve giriş kodu korur. Bilerek açmadıysanız `tailscale funnel reset` ile kapatın.

# t-816: whether Windows Firewall lets other machines reach the hub (Windows only).
doctor-firewall-allowed = Windows Güvenlik Duvarı, diğer makinelerin { $public ->
        [yes] özel ve ortak ağlarda
       *[no] özel ağlarda
    } Agora'ya ({ $program }) ulaşmasına izin veriyor.
doctor-firewall-not-allowed = Windows Güvenlik Duvarı'nda diğer makinelerin özel ağlarda Agora'ya ({ $program }) ulaşmasına izin veren bir kural yok. Windows bunu yalnızca bir kez sorar: Windows Güvenliği'nde Güvenlik duvarı ve ağ koruması'nı, sonra Bir uygulamaya güvenlik duvarı üzerinden izin ver'i açın (listede yoksa Başka bir uygulamaya izin ver) ve onun için Özel'i işaretleyin.
doctor-firewall-blocked = Bir Windows Güvenlik Duvarı kuralı, diğer makinelerin özel ağlarda Agora'ya ({ $program }) ulaşmasını engelliyor. O kuralı Gelişmiş Güvenlik Özellikli Windows Defender Güvenlik Duvarı'nda Gelen Kuralları altında kapatın.

# ADR-0067 rung 4: hub'ın önündeki güvenilen ters vekil veya tünel (`agora remote proxy`).
remote-proxy_header_invalid = "{ $header }" istemci adresini taşıyan başlık olamaz: vekilin her zaman kendisinin koyduğu, sade bir başlık adı kullanın (harf, rakam ve tire); tünel sağlayıcınızın belgelediği başlık gibi. Hiçbir şey değiştirilmedi.
remote-proxy_host_invalid = "{ $host }" Agora'nın yanıtlayabileceği bir ad değil: `agora.example.com` gibi sade, herkese açık bir ana makine adı kullanın (adres, joker karakter ve port olmaz; en çok 4). Hiçbir şey değiştirilmedi.
remote-proxy_addr_invalid = "{ $addr }" vekilin bağlantı kurarken kaynak olarak kullanabileceği bir adres değil (en çok 4). Bu makinedeki bir vekil için adres gerekmez. Hiçbir şey değiştirilmedi.
remote-proxy-on = Agora artık bu makinedeki bir ters vekile güveniyor: yalnızca { $hosts } adlarını (ve bu makinenin kendi adlarını) yanıtlar ve ziyaretçinin gerçek adresini yalnızca "{ $header }" başlığından alır. Çalışan Agora bunu birkaç saniye içinde alır. Vekiliniz isteği 127.0.0.1'e iletirken Host başlığında da bu adresi gönderiyor ve istemci adresi başlığını eklemiyorsa ziyaretçiler bu makinedeki sahip gibi görünür: herkese açık Host adını ve başlığı ayarlayın, parolanın sorulduğunu dışarıdan (mobil veri) deneyin.
remote-proxy-access-hint = Agora artık bu vekil üzerinden internetten erişilebilir. Şiddetle önerilir: ana makine adının önüne tek oturum açma (SSO) sağlayan bir erişim katmanı koyun (Cloudflare Tunnel için Cloudflare Access); böylece giriş sayfasına yalnızca belirlediğiniz kişiler ulaşır. Ekran parolası ve giriş kodu ikinci kilittir, birincisi değil.
remote-proxy-listen-hint = Agora bu makinenin ötesinde de dinliyor, yani vekil olmadan da erişilebilir. Vekilin tek yol olması için yerel bir adreste başlatın (`agora --listen 127.0.0.1:7443`).
remote-status-proxy = Güvenilen vekil: açık, { $hosts } adlarını yanıtlar, gerçek adres "{ $header }" başlığından. Vekiliniz isteği 127.0.0.1'e iletirken Host başlığında da bu adresi gönderiyor ve istemci adresi başlığını eklemiyorsa ziyaretçiler bu makinedeki sahip gibi görünür: herkese açık Host adını ve başlığı ayarlayın, parolanın sorulduğunu dışarıdan (mobil veri) deneyin.
remote-proxy-warning = Güvenilen vekil üzerinden internetten erişilebilir. Onu yalnızca vekilin kendi erişim kuralları, ekran parolası ve giriş kodu korur. `agora remote off` ile kapatın. Vekiliniz isteği 127.0.0.1'e iletirken Host başlığında da bu adresi gönderiyor ve istemci adresi başlığını eklemiyorsa ziyaretçiler bu makinedeki sahip gibi görünür: herkese açık Host adını ve başlığı ayarlayın, parolanın sorulduğunu dışarıdan (mobil veri) deneyin.
remote-status-proxy-damaged = Güvenilen vekili açan dosya bozuk. Çalışan bir Agora son sağlam ayarları korur (Host ve Origin denetimleri dahil); şimdi başlayan bir Agora hiçbir vekile güvenmez ve Host ile Origin denetlemez. `agora remote off` çalıştırın, sonra `agora remote proxy` komutunu yeniden verin.
remote-proxy_busy = Ters vekile yapılan başka bir değişiklik (pencereden ya da başka bir komuttan) 10 saniye içinde bitmedi. Hiçbir şey değiştirilmedi; yeniden deneyin.
remote-off-proxy-busy = Ters vekil kapatılmadı: ona yapılan başka bir değişiklik 10 saniye içinde bitmedi. Yukarıda söylenenler kapatıldı; vekil için `agora remote off` komutunu yeniden çalıştırın.
remote-off-proxy = Agora artık ters vekile güvenmiyor (çalışan Agora bunu birkaç saniye içinde fark eder).
doctor-remote-proxy-on = Agora, güvenilen bir vekil üzerinden internetten erişilebilir ({ $hosts }, adres "{ $header }" başlığından). O ana makine adının önüne tek oturum açma sağlayan bir erişim katmanı koyun; bilerek açmadıysanız `agora remote off` ile kapatın. Vekiliniz isteği 127.0.0.1'e iletirken Host başlığında da bu adresi gönderiyor ve istemci adresi başlığını eklemiyorsa ziyaretçiler bu makinedeki sahip gibi görünür: herkese açık Host adını ve başlığı ayarlayın, parolanın sorulduğunu dışarıdan (mobil veri) deneyin.
doctor-remote-proxy-listen = Güvenilen bir vekil açık, ama Agora bu makinenin ötesinde { $addr } adresinde dinliyor. Vekilin tek yol olması için Agora'yı yerel bir adreste başlatın.
doctor-remote-proxy-damaged = Güvenilen vekili açan dosya bozuk. Çalışan bir Agora son sağlam ayarları korur (Host ve Origin denetimleri dahil); şimdi başlayan bir Agora hiçbir vekile güvenmez ve Host ile Origin denetlemez. `agora remote off` çalıştırın, sonra `agora remote proxy` komutunu yeniden verin.
cli-hub-proxy-on = Güvenilen vekil: açık. Agora { $hosts } adlarını yanıtlar ve onun üzerinden internetten erişilebilir.
hold-failed = Terminal tutucu başlatılamadı: { $message }
cli-agent-install-about =
    { $display } ({ $name }) { $version } sürümü, { $platform } için yalnızca bu makineye kurulmak üzere:
      İndirme:    { $url }
      SHA-256:    { $sha256 }
      İmza:       { $signature }
      Yayımcı:    { $publisher } (anahtar { $key })
      Klasör:     { $dir }
      Sonra:      sürümünü doğrulamak için yeni program "{ $verify }" ile çalıştırılır.
    Program sizin kullanıcınız olarak, dosyalarınızla çalışır. Agora klasörü dışında hiçbir şey değişmez, yönetici olarak hiçbir şey çalışmaz.
cli-agent-install-tree = İndirilen bir klasör: "{ $root }" içindeki şu { $count } dosya oraya yazılır ve çalışan program "{ $entrypoint }" olur.
cli-agent-install-tree-file =   { $path }
cli-agent-install-tree-program =   { $path } (bir program)
cli-agent-install-signature-none = yok (yalnızca sağlama toplamı)
cli-agent-install-signature-by = { $url } adresindeki ayrık imza, "{ $key }" anahtarınızla denetlenir
cli-agent-install-ask-name = Kurmak için ajanın adını ({ $name }) yazın; durdurmak için başka bir şey yazın:
cli-agent-install-ask-go-back = { $installed } kurulu ve bu daha eski bir sürüm. Geri dönmek için sürümü ({ $version }) yazın:
cli-agent-install-done = { $name } { $version } kuruldu. Program şurada: { $launcher }. Agora kabuk profilinizi düzenlemez; sonraki bir sürüm bu klasöre bakana kadar başlattığı ajanlar programı burada bulmaz. Çalışan ajanlara dokunulmadı.
cli-agent-install-current = { $name } { $version } zaten kurulu.
cli-agent-install-no-list = İmzalı listeyi ve kök anahtarını verin: --list DOSYA ve --root-key HEX ya da DOSYA (ya da anahtarı Agora klasörüne agent-list-root-key adıyla kaydedin). Hiçbir şey değişmedi.
cli-agent-install-err-index-invalid = Ajan listesi kabul edilemedi ({ $code }: { $detail }). Hiçbir şey değişmedi.
cli-agent-install-err-list-state = Bu makinenin kabul ettiği en yeni ajan listesinin kaydı ({ $path }) okunamıyor ({ $code }: { $detail }), bu yüzden hiçbir liste kabul edilmiyor: aksi halde eski bir liste geri getirilebilirdi. Bunu beklemiyorsanız önce o dosyayı neyin değiştirdiğini bulun. Baştan başlamak için { $path } dosyasını silin ve kurulumu yayıncının en yeni listesiyle yeniden çalıştırın: o liste ilk liste olarak kabul edilir ve sürümü kaydedilir. Hiçbir şey değişmedi.
cli-agent-install-err-not-approved = Kurulmadı: ajanın adı burada yazılmadı ({ $code }: { $detail }). Hiçbir şey değişmedi.
cli-agent-install-err-download-failed = İndirme yapılamadı ({ $code }: { $detail }). Hiçbir şey değişmedi.
cli-agent-install-err-checksum-mismatch = İndirilen dosya listedeki sağlama toplamıyla uyuşmuyor ({ $code }). Hiçbir şey değişmedi.
cli-agent-install-err-signature-invalid = İndirilen dosyanın imzası doğrulanamadı ({ $code }: { $detail }). Yayıncı anahtarı eksikse listedeki anahtar adını kullanarak Agora klasöründeki agent-keys/<key>.pub dosyasını kontrol edin. Diğer durumlarda doğrulama aracını ve yayıncının indirme dosyasını kontrol edin.
cli-agent-install-err-disk-full = Kurulum için yeterli boş disk alanı yok ({ $code }). Yer açıp yeniden deneyin.
cli-agent-install-err-verify-failed = Yeni program beklenen sürümü bildirmedi ({ $code }: { $detail }). Yeni sürüm kaldırıldı; daha önce kurulu sürüm varsa değişmedi.
cli-agent-install-err-timeout = Çok uzun sürdü ({ $code }: { $detail }). Hiçbir şey değişmedi.
cli-agent-install-err-unsupported-platform = Listede bu sistem için indirme yok ({ $code }: { $detail }). Hiçbir şey değişmedi.
cli-agent-install-err-in-progress = Bu makinede başka bir kurulum çalışıyor ({ $code }). Hiçbir şey değişmedi.
cli-agent-install-err-revoked = Listenin { $detail } yayıncısının yetkisi kaldırılmış ({ $code }). Hiçbir şey değişmedi.
cli-agent-install-err-downgrade = { $detail } sürümü kurulu ve liste daha eskisini gösteriyor ({ $code }). Eski sürüme gitmek için --go-back ekleyin. Hiçbir şey değişmedi.
cli-agent-install-err-unsupported-format = Bu kayıt burada kurulamaz ({ $code }: { $detail }): indirilen dosya bu makinenin okuyabildiği bir program ya da .tar.gz değil, ya da arşiv güvensiz veya programı tek bir düz dosya olarak içermiyor. Hiçbir şey değişmedi.
cli-agent-install-err-not-offered = Liste bu ajanı indirme olarak sunmuyor ({ $code }: { $detail }). Hiçbir şey değişmedi.
cli-agent-install-err-tool-missing = Bunun için gereken bir program kurulu değil: { $detail } ({ $code }). Hiçbir şey değişmedi.
cli-agent-install-err-io-failed = Bir dosya yazılamadı ({ $code }: { $detail }). Hiçbir şey değişmedi.
cli-agent-install-err-conflict = Bu ad kullanılamaz ({ $code }: { $detail }): başka bir ajan bu program adına zaten sahip ya da ajanın adı bin. Hiçbir şey değişmedi.
cli-agent-install-err-approval-mismatch = Kurulmadı: bu makinenin şimdi kuracağı şey onaylanan şey değil ({ $code }: { $detail }). Hiçbir şey değişmedi; yeniden bakıp yeniden onaylayın.
cli-agent-source-added = İmzalı ajan listesi sürüm { $version } ({ $count } ajan) bu makinenin kendi listesi olarak { $path } içinde saklandı. Pencere artık bunları bu makinede sunabilir (`agents.install` politikası); her kurulum yine bir kişinin onayını ister.
cli-agent-source-no-root-key = Listeyi doğrulayacak kök anahtar yok: 64 karakterlik anahtarı { $path } olarak kaydedin. Hiçbir şey değişmedi.
cli-github-post-commit-disabled = Önce yerel hizmetin github.toml dosyasında local_post_commit ayarını etkinleştirin.
cli-github-post-commit-failed = Yerel Git izleyicisine bildirim gönderilemedi.
cli-github-forget-bad-id = Eylemin kimliğini verin: pencerenin gösterdiği gibi 32 onaltılık karakter.
cli-github-forget-node-running = Yerel hizmet çalışıyor ve aynı kaydı yazıyor. Önce durdurun (agora down) ve bu bitene kadar durdurulmuş kalsın.
cli-github-forgot = GitHub eylemi { $action } unutuldu. Bu öğeye başka bir eylem göndermeden önce GitHub'da iki kez olmadığını kontrol edin.
cli-github-forget-none = Bu makinede sonucu bilinmeyen { $action } GitHub eylemi yok. Hiçbir şey değişmedi.
cli-github-forget-failed = GitHub eylemlerinin kaydı okunamadı ya da yazılamadı. Hiçbir şey değişmedi.
cli-github-not-a-project = { $path } bu makinede bir proje klasörü değil. Komutu projenin klasöründe çalıştırın ya da --project ile adını verin.
cli-github-connected = Bu makine artık { $repository } deposunun açık işlerine kendi gh oturumuyla salt okunur olarak erişiyor. Projeyi görebilen herkes başlıkları görür.
cli-github-connected-private = Bu makine artık { $repository } deposunun açık işlerine kendi gh oturumuyla salt okunur olarak erişiyor. Depo gizli: projeyi görebilen herkes başlıklarını görür.
cli-github-disconnected = Bu makine artık projenin GitHub’ını gh oturumuyla okumuyor. Varsa GitHub App bağlantısı kalır.

## agora agent explain: yakalanmış bir ekranda hangi ekran kuralının karar verdiği. Kural kimlikleri, bölgeler ve durumlar manifestin kendi sözcükleridir.
cli-explain-header = Ajan türü { $kind } ({ $source ->
        [built-in] yerleşik
        [registry] herkese açık ajan listesinden
        [update] yerleşik, güncellenmiş ekran kurallarıyla
       *[folder] tanım dosyaları klasöründen
    }), ekran { $cols }x{ $rows } boyutunda yeniden oynatıldı.
cli-explain-region = Kuralların { $region } bölgesinde okuduğu:
cli-explain-region-empty = (boş)
cli-explain-region-cut = (önceki { $count } satır gösterilmiyor)
cli-explain-rule-matched = EŞLEŞTİ { $id } → { $state } (öncelik { $priority }, { $region })
cli-explain-rule-own-missing = hayır   { $id } → { $state } (öncelik { $priority }, { $region }): kendi metni ekranda yok
cli-explain-rule-all-missing = hayır   { $id } → { $state } (öncelik { $priority }, { $region }): all[{ $index }] ekranda yok
cli-explain-rule-any-missing = hayır   { $id } → { $state } (öncelik { $priority }, { $region }): "any" koşullarının hiçbiri ekranda yok
cli-explain-rule-not-present = hayır   { $id } → { $state } (öncelik { $priority }, { $region }): not[{ $index }] ekranda var
cli-explain-rule-anchor-missing = hayır   { $id } → { $state } (öncelik { $priority }, { $region }): bölgesinin dayandığı çapa ekranda yok
cli-explain-decided = Karar: { $state }, { $id } kuralıyla (en yüksek öncelikten başlayarak ilk eşleşen).
cli-explain-undecided = Karar: yok. Hiçbir kural eşleşmedi; yerel hizmet ajanın önceki durumunu korur.
cli-explain-held = Karar: { $id } kuralı durumu koruyor. Yerel hizmet ajanın durumunu olduğu gibi bırakır ve bu ekrana bir şey yazmaz.
cli-explain-note = Bunlar yalnızca ekran kurallarıdır. Ajanın kendisinin bildirdiği durum (kancaları, ACP ya da adaptör üzerinden) bunlardan önce gelir.
cli-explain-no-rules = { $kind } türünün ekran kuralı yok, bu yüzden ekranından durum okunmaz ve burada açıklanacak bir şey yok. Ajanın bildirdiği durum ya da yerel hizmetin kendi verdiği durum (çıkınca bitti gibi) bu raporun dışındadır.
cli-explain-unknown-kind = Burada "{ $kind }" adlı bir ajan türü yok. Çalışan bir yerel hizmetin sunduğu türleri "agora agent kinds" listeler.
cli-explain-bad-file = Ekran dosyası { $path } okunamadı: { $reason }
cli-explain-file-too-large = Ekran dosyası { $path } { $max } bayttan büyük; yakalanmış bir ekran değil.
cli-explain-manifest-problem = Tanım dosyası { $path } atlandı, yerel hizmet de atlar: { $reason }
cli-explain-bad-size = --size terminal boyutunu SÜTUNxSATIR olarak alır, örneğin 120x40 (her biri 2 ile 1000 arasında).
# ADR-0064: `agora workspaces` ve `agora workspaces clean`.
cli-workspaces-empty = Bu yerel hizmetin oluşturduğu ve hâlâ diskte duran bir çalışma alanı yok.
cli-workspaces-summary = { $count } çalışma alanı, toplam { $size }; { $cleanable } tanesi şununla silinebilir: agora workspaces clean
cli-workspaces-ledger-unreadable = Yerel hizmetin ajan kaydı okunamadı, bu yüzden hangi çalışma alanlarının kullanımda olduğu bilinemiyor. Hiçbir şey değiştirilmedi.
cli-workspaces-node-unasked = Yerel hizmet çalışıyor ama hangi ajanları çalıştırdığı sorulamadı. Hiçbir şey silinmedi.
cli-workspaces-removed = { $path } çalışma alanı silindi
cli-workspaces-would-remove = { $path } çalışma alanı silinecekti
cli-workspaces-forgotten = { $path } çalışma alanı zaten yoktu; artık listelenmiyor.
cli-workspaces-kept = { $path } çalışma alanı tutuldu: { $reason ->
        [changes] commit edilmemiş değişiklikleri ya da Git'in değişiklik denetiminde atlayabileceği dosyaları var
        [submodules] çalışma kopyası bulunan bir alt modül ya da saklanan alt modül verisi var
        [unmerged] diğer yerel dallarda ve uzak depo izleme dallarında bulunmayan commit'leri olabilir
        [links-moved] Git bağlantıları değiştirilmiş, deposuna güvenilemez
        [in-use] orada bir ajan çalışıyor ya da içindeki bir şey bir programda açık
        [moved] artık yerel hizmetin onu oluşturduğu yerde değil
        [ignored] Git'in yok saydığı ama gerekebilecek dosyalar var: { $paths }
       *[other] Git onu denetleyemedi
    }
cli-workspaces-clean-summary = { $removed } silindi, { $kept } bırakıldı (her birinin nedeni yukarıda).
cli-workspaces-clean-dry-summary = { $removed } silinecekti, { $kept } bırakılacaktı. Hiçbir şey değiştirilmedi.

cli-hub-task-parent-notices-enabled = { $project } projesinin ortak görev listesinde üst ajanlara görev kabul bildirimi gönderilecek.
cli-hub-task-review-enabled = { $project } projesinin ortak görev listesinde İnceleme kullanılacak.
# t-2417: tek makinede tutulan görev listesi. İnceleme o makinenin yerel hizmet ilkesinde açılır.
cli-hub-task-review-local-board = { $project } projesi tek bir makinenin kendi görev listesini kullandığı için Agora'nın İnceleme ayarı burada geçerli değil. İncelemeyi o makinenin yerel hizmet ilkesinde açın: board.local_review = { $project }

cli-alternates-node-required = Bu makinedeki ajanlar listelenemedi. Yerel hizmeti başlatıp yeniden deneyin.
cli-alternates-invalid = Bu çalışma kopyasında desteklenen doğrudan yerel Git nesne depoları yok.
cli-alternates-agent-in-use = Bir ajan bu çalışma kopyasını, ilişkili bir çalışma alanını veya Git nesne depolarından birini kullanıyor.
cli-alternates-write-failed = Yerel hizmetin güvenilen Git nesne depoları güncellenemedi.
cli-alternates-trusted = { $path } için kaydedilen Git nesne depolarına güvenildi.
cli-alternates-untrusted = Çalışma kopyasının güvenilen Git nesne depoları kaydı kaldırıldı.
doctor-trusted-alternates = { $detail } için Git nesne depoları kayıtlı.
doctor-trusted-alternates-unreadable = Yerel hizmetin güvenilen Git nesne depoları kaydı okunamadı.

cli-confinement-enabled = { $file } yazıldı ve yüklendi: { $program } programının her kısıtlı ajana kendine ait bir kullanıcı ve bağlama ad alanı vermesine izin veriyor, başka hiçbir şeyi değiştirmiyor. Kısıtlı ajanlar yerel hizmetin bir sonraki başlangıcından itibaren kendilerine ait bir /dev/shm alır (yerel hizmeti yeniden başlatın). Bir güncelleme { $program } programını taşırsa bunu yeniden çalıştırın; `agora doctor` ne zaman gerektiğini söyler.
cli-confinement-disabled = Agora'nın AppArmor profili kaldırıldı. Kısıtlı ajanlar yerel hizmetin bir sonraki başlangıcından itibaren eskisi gibi başlar.
cli-confinement-none = Kaldırılacak bir Agora AppArmor profili yok.
cli-confinement-programs-forgotten = { $path } kısıtlı ajanlara yeniden kapatıldı.
cli-confinement-programs-gone = { $path } artık yok: listeden çıkarıldı.
cli-confinement-programs-replaced = { $path } artık açılan klasör değil, başka bir klasör; izinleri olduğu gibi bırakıldı: listeden çıkarıldı.
cli-confinement-programs-failed = { $path } kısıtlı ajanlara kapatılamadı: şu anda izinlerini değiştiremezsiniz. Listede kalıyor; bunu daha sonra yeniden çalıştırın.
cli-confinement-programs-none = Kısıtlı ajanlara açık tutulan bir program klasörü yok.
cli-confinement-programs-agents-running = Kısıtlı ajanlar çalışıyor: önce onları durdurun ("agora down --agents"), sonra bunu yeniden çalıştırın. Hiçbir şey değiştirilmedi.
cli-confinement-programs-unreadable = Kısıtlı ajanlara açık tutulan program klasörlerinin listesi ({ $path }) okunamıyor. Hiçbir şey değiştirilmedi.
cli-confinement-folder-fits = { $path } kısıtlı ajanlara zaten uygun: hiçbir şey değiştirilmedi.
cli-confinement-folder-fitted = { $path } klasörünün ve içinde izinlerini ondan alan her şeyin izinleri değiştirildi: artık yalnızca siz, SYSTEM ve Administrators kullanabilir (Authenticated Users ya da Users gibi diğer hesaplar sahip oldukları erişimi kaybeder) ve klasör izinlerini üstündeki klasörden almıyor.
    Önce: { $before }
    Sonra: { $after }
    Önceki hali { $record } dosyasında tutuluyor. `agora confinement prepare-folder "{ $path }" --undo` onu geri getirir.
cli-confinement-folder-restored = { $path } klasörüne (ve içinde izinlerini ondan alan her şeye) `prepare-folder` öncesindeki izinleri geri verildi. Şimdi: { $after }
cli-confinement-folder-still-refused = { $path } yolunda kısıtlı bir ajan başlatmak yine reddedilir: { $reason ->
        [label_failed] orada etiketini değiştiremezsiniz.
        [broad_write_grant] her kullanıcının yazmasına izin veriyor.
       *[other] izinleri buna izin vermiyor.
    } Bu yolun kendine ait izinleri var ve bu komut onları değiştirmez: onları elle değiştirin ya da onun için de `agora confinement prepare-folder` çalıştırın.
cli-confinement-folder-record-unsaved = { $record } dosyasındaki kayıt güncellenemedi: --undo çalıştırmadan önce bu dosyaya bakın.
cli-confinement-folder-refused = { $reason ->
    [not_needed] Bu sistemde kısıtlı ajanlar böyle bir adıma ihtiyaç duymaz: hiçbir şey değiştirilmedi.
    [not_folder] { $path } yolunda bir klasör yok.
    [is_link] { $path } bir bağlantı ya da birleşim noktası (junction): klasörün kendisini verin. Hiçbir şey değiştirilmedi.
    [drive_root] { $path } bir sürücünün kökü ve sürücüdeki her klasör izinlerini ondan alır: bu komut yalnızca altındaki bir klasörü, örneğin bir projeninkini değiştirir. Hiçbir şey değiştirilmedi.
    [profile_root] { $path } kullanıcı profiliniz ya da onu içeren bir klasör: bunlar kısıtlı ajanlara zaten uygun ve izinleri Windows'un verdiği gibi kalır. Hiçbir şey değiştirilmedi.
    [system_folder] { $path } Windows klasörü, Program Files ya da ProgramData veya bunların içindeki bir klasör: Windows ve oraya kurulan programlar sahip olduğu izinlere ihtiyaç duyar. Hiçbir şey değiştirilmedi.
    [other_profile] { $path } başka bir kullanıcının profilinde (ya da Public içinde): değiştirmek size düşmez. Hiçbir şey değiştirilmedi.
    [unreadable] { $path } klasörünün izinleri ya da önceki halinin kaydı okunamadı. Hiçbir şey değiştirilmedi.
    [denied] { $path } klasörünün izinleri değiştirilemedi: onları değiştiremezsiniz (klasör sizin değil) ya da içindeki bir klasöre ulaşılamadı. Bir kısmı değiştiyse `agora confinement prepare-folder "{ $path }" --undo` önceki halini geri getirir.
    [no_record] `prepare-folder` komutunun { $path } klasörünü değiştirdiğine dair bir kaydı yok, bu yüzden geri getirilecek bir şey yok.
    [changed_since] { $path } klasörünün izinleri `prepare-folder` onu uygun hale getirdikten sonra değişti, bu yüzden oldukları gibi bırakıldı ve kaydı tutuluyor.
   *[other] { $path } değiştirilemedi.
}
cli-confinement-refused = { $reason ->
    [not_root] Bu adım sistemin AppArmor profillerini değiştirir, bu yüzden yalnızca root olarak çalışır: sudo ile yeniden çalıştırın.
    [not_linux] Bu adım yalnızca Linux içindir.
    [no_apparmor] Bu sistemde kullanıcı ad alanı kuralları olan bir AppArmor (AppArmor 4) yok, değiştirilecek bir şey yok: kısıtlı ajanlar yine de kendi ad alanlarını alamıyorsa `agora doctor` nedenini söyler.
    [bad_program] Bu programın yolu bir AppArmor profiline olduğu gibi yazılamaz (göreli bir yol; içinde tırnak, ters eğik çizgi ya da AppArmor'un desen olarak okuduğu bir karakter, örneğin * ? [ ] { } @, var; veya böyle bir dosya yok).
    [program_writable] Profil yalnızca root'a ait bir programa verilir: bu program ya da üstündeki bir klasör root dışında başkaları tarafından yazılabiliyor ve onu yazabilen herkes oraya herhangi bir program koyup kullanıcı ad alanı alabilir. root'a ait bir kopya kurun, örneğin `sudo install -o root -g root -m 0755 "$(command -v agora)" /usr/local/bin/agora`, ve bu adımı onun için çalıştırın: `sudo /usr/local/bin/agora confinement enable-namespaces`.
    [profile_exists] /etc/apparmor.d bu adla bu adımın yazmadığı bir profil içeriyor (programı sınırlıyor olabilir): olduğu gibi bırakıldı. Ona bakın, gitmesi gerekiyorsa başka bir yere taşıyın, sonra bu adımı yeniden çalıştırın.
    [parser_failed] AppArmor profili reddetti; başka hiçbir şey değişmedi.
   *[other] Profil yazılamadı ya da kaldırılamadı.
}

# ADR-0156 slice 1 (t-2286): `agora quota` on the hub's machine, signed by this machine's terminal key. Needs a native read.
cli-quota-no-hub = { $dir } klasöründen çalışan bir Agora yok. `agora quota` Agora'nızın tuttuğu ayarları değiştirir; bu yüzden onu Agora'yı çalıştıran makinede çalıştırın.
cli-quota-hub-unreachable = Agora yanıt vermedi ({ $reason }). Hiçbir şey değiştirilmedi.
cli-quota-not-supported = Bu Agora henüz plan limiti ayarlarını tutmuyor. Hiçbir şey değiştirilmedi.
cli-quota-no-key = Bu makinenin terminal anahtarı yok (tui-device.p8). Bu makineden sahip olarak bir kez `agora tui` ile oturum açın, sonra yeniden deneyin.
cli-quota-bad-group = { $group } bir grup adı değil. 1 ile 64 arası küçük harf, rakam ve tire kullanın; örneğin team-max.
cli-quota-bad-route = { $route } bir yol değil. Bir grup (team-max) ya da bir makine ve ajan türü (laptop/claude-code) yazın.
cli-quota-group-set = { $machine }, { $kind } plan limitlerini (varsayılan oturumu) { $group } grubuna koyuyor.
cli-quota-group-set-account = { $machine }, { $kind } plan limitlerini ({ $account } hesabı) { $group } grubuna koyuyor.
cli-quota-group-cleared = { $machine } artık { $kind } plan limitleri (varsayılan oturumu) için bir grup tutmuyor.
cli-quota-group-cleared-account = { $machine } artık { $kind } plan limitleri ({ $account } hesabı) için bir grup tutmuyor.
cli-quota-project-on = { $project } projesi: ajanları plan limitlerini görüyor.
cli-quota-project-off = { $project } projesi: ajanları plan limitlerini görmüyor.
cli-quota-project-routes = Kullanabileceği yollar: { $routes }
cli-quota-project-no-routes = Kullanabileceği yollar: yalnızca çalışan ajanlarının zaten kullandıkları.
cli-quota-project-signed = { $device } cihazı ayarladı.
cli-quota-project-never-set = Bunu henüz kimse ayarlamadı.
cli-quota-project-disclosure = Bundan sonra bu projenin ajanları ve projenin her üyesi, makinelerinin her birinin planının ne kadarının kullanıldığını görür; diğer projelerinizin o makinelerdeki kullanımı da buna dahildir. Her makine yalnızca kendi quota.share_to_projects ayarı açıksa paylaşır.
cli-quota-machine-not-sharing = { $machine } grubu almadı: bağlı değil ya da plan limitlerini projelerle paylaşmıyor (kendi quota.share_to_projects ayarı kapalı). Hiçbir şey değiştirilmedi.
# ADR-0156 slice 2 (t-2155): `agora quota show` ve `agora task advice`, yalnızca okur.
cli-quota-view-not-supported = Bu Agora plan limitlerini henüz projelere göstermiyor.
cli-quota-groups-none = Henüz hiçbir makineye plan limiti grubu atamadınız.
cli-quota-groups-default = { $machine }: { $kind } (varsayılan oturumu) { $group } grubunda.
cli-quota-groups-account = { $machine }: { $kind } ({ $account } hesabı) { $group } grubunda.
cli-quota-groups-default-cleared = { $machine }: { $kind } (varsayılan oturumu) bir grupta değil.
cli-quota-groups-account-cleared = { $machine }: { $kind } ({ $account } hesabı) bir grupta değil.
cli-quota-show-off = { $project } projesi plan limitlerini ajanlarıyla paylaşmıyor.
cli-quota-show-title = { $project } projesinin plan limitleri:
cli-quota-show-no-routes = Bu projenin kullanabileceği yollar için henüz kullanım bilgisi alınmadı.
cli-quota-show-not-shared = Kendi ayarlarıyla paylaşmayanlar: { $machines }
cli-quota-show-allowed = { $route } yolu ({ $kind }): { $machines } üzerinde başlatılabilir.
cli-quota-show-allowed-nowhere = { $route } yolu ({ $kind }): bu projenin hiçbir makinesi onu başlatamaz.
cli-quota-show-agent = { $agent } ajanı ({ $kind }) { $route } yolunda: { $give ->
        [ok] bu ajana görev verebilirsiniz
       *[other] bu ajana görev veremezsiniz
    }.
cli-quota-show-agent-no-route = { $agent } ajanı ({ $kind }), yolu bilinmiyor: { $give ->
        [ok] bu ajana görev verebilirsiniz
       *[other] bu ajana görev veremezsiniz
    }.
cli-quota-route-ready = { $route } ({ $kind }): hazır, { $level ->
        [ok] bolca kaldı
        [low] azalıyor
       *[critical] az kaldı
    } ({ $window } { $age } dk önce { $machine } üzerinde görüldü, { $resets } dk sonra sıfırlanır).
cli-quota-route-fresh-not-ready = { $route } ({ $kind }): { $age } dk önce { $machine } üzerinde görüldü, ama tek bir hesaba bağlı değil, kapasite sayılmaz.
cli-quota-route-exhausted = { $route } ({ $kind }): tükendi ({ $window } { $age } dk önce { $machine } üzerinde görüldü, { $resets } dk sonra sıfırlanır).
cli-quota-route-reset = { $route } ({ $kind }): kullanım dönemi yenilendi ve o zamandan beri yeni kullanım bilgisi alınmadı.
cli-quota-route-never-observed = { $route } ({ $kind }): henüz bir şey görülmedi.
cli-quota-route-never-observed-no-kind = { $route }: henüz bir şey görülmedi.
cli-quota-route-unknown = { $route } ({ $kind }): bilinmiyor, { $reason ->
        [aged] son okuma çok eski ({ $age } dk)
       *[other] okuma değerlendirilemedi
    }.
cli-advice-title = { $task } görevinin gidebileceği yerler (yalnızca bilgi gösterilir; hiçbir şey taşınmaz):
cli-advice-holder = Görevi üstlenen: { $agent }; kullandığı plan:
cli-advice-lease = { $path } yolunu { $left } dk daha tutuyor.
cli-advice-ranked = En iyisi önce:
cli-advice-listed = Şimdi değil:
cli-advice-excluded = Değerlendirmeye alınmayanlar:
cli-advice-agent = { $who } ({ $kind }, { $route }){ $place ->
        [same_checkout] , görevi üstlenen ajanın çalışma kopyasında
        [same_machine] , görevi üstlenen ajanın makinesinde
        [other_machine] , başka bir makinede
       *[other] {""}
    }
cli-advice-start = { $who } üzerinde { $kind } başlat ({ $route } yolu)
cli-advice-why = { $reason ->
        [exhausted] çünkü planı tükendi
        [same_group_exhausted] çünkü görevi üstlenen ajanla aynı planı kullanıyor ve plan limiti doldu
        [reset] çünkü kullanım dönemi yenilendi ve o zamandan beri yeni kullanım bilgisi alınmadı
        [unknown] çünkü planı bilinmiyor
        [not_shared] çünkü makinesi plan limitlerini paylaşmıyor
        [route_not_allowed] çünkü proje onun yolunu kullanamaz
        [no_access] çünkü bu ajana görev veremezsiniz
        [no_machine] çünkü projenin hiçbir makinesi onu başlatamaz
       *[other] çünkü { $reason }
    }
cli-advice-none-ready = Şu an hazır bir yer yok.

# ADR-0156 slice 3 (t-3205 S9): `agora task checkpoint` (yalnızca okur) ve `agora task transfer` (sahibin bir ara kayıtta devretmesi).
cli-task-no-hub = { $dir } klasöründen çalışan bir Agora yok. `agora task` komutunu görev listelerini gösteren Agora'nın çalıştığı makinede çalıştırın.
cli-task-hub-unreachable = Agora yanıt vermedi ({ $reason }). Hiçbir şey değiştirilmedi.
cli-task-not-found-shared = { $task } görevi { $project } projesinin ortak görev listesinde yok ya da bu görevi göremiyorsunuz.
cli-task-not-found-board = { $task } görevi { $project } projesi için { $machine } makinesinin kendi görev listesinde yok ya da bu görevi göremiyorsunuz.
cli-task-title-held = { $task } görevi ({ $title }), { $holder } üzerinde.
cli-task-title-open = { $task } görevi ({ $title }) açık: hiçbir ajan üstlenmedi.
cli-task-title-done = { $task } görevi ({ $title }) bitti.
cli-task-no-checkpoint = Şu anki üstlenmede ara kayıt yok.
cli-task-checkpoint = { $holder } ajanının { $claim } numaralı üstlenmeye ait ara kaydı, { $age } dk önce yazıldı. Kendi sözleri:
cli-task-checkpoint-line = {"  | "}{ $line }
cli-task-checkpoint-commits = Commit'ler: { $commits }
cli-task-checkpoint-branch = Dal: { $branch }
cli-task-checkpoint-paths = Dosyalar: { $paths }
cli-task-checkpoint-unchecked = Henüz denetlenmedi: diğer ajanın proje kopyası görev devredilirken denetlenir.
cli-task-checkpoint-check = { $reach ->
        [reachable] { $machine } makinesindeki proje kopyasında commit'leri ve dalı var ({ $age } dk önce denetlendi){ $released ->
            [yes] {""}
           *[other] , ama görevi üstlenen ajan o sırada bazı dosyaları hâlâ kilitli tutuyordu
        }.
        [not_reachable] { $machine } makinesindeki proje kopyasında { $missing } yok ({ $age } dk önce denetlendi).
       *[other] { $machine } bunu denetlemedi.
    }
cli-task-last-transfer-owner = En son sizin tarafınızdan { $from } ajanından { $to } ajanına devredildi, { $age } dk önce (üstlenme numarası: { $claim }).
cli-task-last-transfer-leader = En son lider { $leader } tarafından { $owner } adına { $from } ajanından { $to } ajanına devredildi, { $age } dk önce (üstlenme numarası: { $claim }).
cli-task-last-transfer-leader-node = En son lider { $leader } tarafından { $from } ajanından { $to } ajanına devredildi, { $age } dk önce (üstlenme numarası: { $claim }).
cli-task-bad-id = --id, bir devrin yazdığı 32 onaltılık karakteri alır.
cli-task-transfer-repeat = { $task } görevinin { $agent } ajanına { $id } devri, { $claim } numaralı üstlenme için yineleniyor.
cli-task-transfer-repeat-stopped = { $agent } o zamandan beri durdu, bu yüzden istek yinelenmedi: ilk yanıt geçerlidir. { $task } görevine agora task checkpoint ile bakın.
cli-task-transfer-not-supported = Bu Agora henüz görev devretmiyor.
cli-task-transfer-done-task = { $task } görevi bitti; devredilecek bir şey yok.
cli-task-transfer-open = { $task } görevini hiçbir ajan üstlenmedi, devredilecek bir şey yok. Bunun yerine bir ajana verin.
cli-task-transfer-same-agent = { $task } görevi zaten { $agent } üzerinde.
cli-task-transfer-no-checkpoint = { $task } görevinin şu anki üstlenmesine ait ara kayıt yok, bu yüzden devredilmedi. Üzerinde çalışan ajan task_checkpoint ile bir tane yazar.
cli-task-transfer-other-machine = { $agent }, { $machine } makinesinde değil. Bir makinenin kendi görev listesindeki görev yalnızca o makinedeki bir ajana devredilebilir.
cli-task-transfer-target-unknown = { $agent }, bu Agora'nın bildiği { $project } projesi ajanlarından biri değil.
cli-task-transfer-target-unproven = Agora, { $agent } ajanını aynı kimlikli daha önceki bir ajandan henüz ayıramıyor; makinesi onu bildirene kadar bekleyip yeniden deneyin.
cli-task-transfer-target-stopped = { $agent } çalışmıyor. Önce başlatın, sonra görevi devredin.
cli-task-transfer-plan = { $task } görevi { $holder } ajanından { $agent } ajanına, ara kaydın ait olduğu { $claim } numaralı üstlenme için devrediliyor. Yanıt gelmezse aynı isteği --id { $id } --claim { $claim } ile yineleyin.
cli-task-transfer-stays = Görevi tutan ajanın commit etmediği değişiklikler çalıştığı yerde kalır; görevle birlikte yalnızca ara kayıtta belirtilenler devredilir.
cli-task-transfer-done = { $task } görevi { $agent } ajanına devredildi (üstlenme numarası: { $claim }).
cli-task-transfer-replayed = { $task } görevi bu istekle zaten { $agent } ajanına devredilmişti (üstlenme numarası: { $claim }); şimdi hiçbir şey değişmedi.
cli-task-transfer-shared-not-yet = Agora ya da hedef makine ortak görev listesinde henüz devir kabul etmiyor. Güncelleme gerekebilir. Hiçbir şey değişmedi.
cli-task-transfer-machine-not-yet = { $machine } henüz devir kabul etmiyor (güncelleme gerekebilir). Hiçbir şey değişmedi.
cli-task-transfer-stale = { $task } görevi bu komut onu okuduktan sonra değişti (başka bir üstlenme ya da devir). agora task checkpoint ile yeniden bakın. Hiçbir şey değişmedi.
cli-task-transfer-target-gone = { $agent }, bu komutun gördüğü haliyle artık çalışmıyor. Hiçbir şey değişmedi.

# t-3205 S6: `agora task take-back`, sahip üstlenilmiş bir görevi geri alır ve görev yeniden açık olur.
cli-task-take-back-not-supported = Bu Agora bir makinenin kendi görev listesindeki görevleri henüz geri alamıyor.
cli-task-take-back-done-task = { $task } görevi bitti; geri alınacak bir şey yok.
cli-task-take-back-open = { $task } görevini hiçbir ajan üstlenmedi, geri alınacak bir şey yok.
cli-task-take-back-no-claim = { $task } görevinde geri almak için bir üstlenme görünmüyor (ara kayıt da, üstlenen ajana yapılmış bir devir de yok). Üstlenmeyi --claim N ile verin.
cli-task-take-back-plan = { $task } görevi { $holder } ajanından { $claim } numaralı üstlenme için geri alınıyor.
cli-task-take-back-done = { $task } görevi yeniden açık: artık { $holder } üzerinde değil.
cli-task-take-back-machine-not-yet = { $machine } henüz görev geri almıyor (güncelleme gerekebilir). Hiçbir şey değişmedi.
cli-task-take-back-stale = { $task } görevi bu komut onu okuduktan sonra değişti (başka bir üstlenme ya da devir). agora task checkpoint ile yeniden bakın. Hiçbir şey değişmedi.
cli-task-take-back-not-held = { $task } görevini şu an hiçbir ajan üstlenmiyor (açık, incelemede ya da bitti). Hiçbir şey değişmedi.

# ADR-0155 slice 2 (t-2128 S5b): `agora team grant`, the owner's grant to a project's leader. Needs a native read.
cli-team-grant-done = { $agent }, { $project } projesinde { $hours } saat boyunca görev verebilir (ekip sürümü { $version }).
cli-team-grant-ended = { $project } projesinin lideri artık görev veremez (ekip sürümü { $version }).
cli-team-grant-no-leader = { $project } projesinde şu an çalışan bir lider yok, bu yüzden bu izin verilecek kimse yok. `agora team lead PROJECT_ID MACHINE/AGENT_ID` ile bir lider seçin ve lider yeniden başladıktan sonra izni yeniden verin.
cli-team-grant-bad-hours = Liderin izni 1 ile 24 saat arası sürer.
cli-team-grant-bad-actions = { $actions } geçerli bir eylem listesi değil. create, give, move_on_quota ve take_back_stale arasından seçim yapıp eylemleri virgülle ayırın.
cli-team-grant-no-key = Bu makinenin terminal anahtarı yok (tui-device.p8). Bu makineden sahip olarak bir kez `agora tui` ile oturum açın, sonra yeniden deneyin.
# t-2128 S7b (c1): `agora team reset-kept`, sahibin bu makinenin Agora'dan tuttuğu ekibi bırakması.
cli-team-reset-kept-usage = Kullanım: agora team reset-kept PROJE_KİMLİĞİ [--data KLASÖR]
cli-team-reset-kept-done = Bu makine { $project } projesinin Agora'nızdan aldığı ekibini artık tutmuyor (ekip sürümü { $version }). Yerel hizmet yeniden başladığında ("agora"), Agora'nızın o ekip hakkındaki bir sonraki bildirimini sürümü ne olursa olsun alır ve içindeki lider iznini yeniden denetler.
cli-team-reset-kept-none = Bu makine { $project } projesinin Agora'nızdan aldığı ekibinden hiçbir şey tutmuyor. Hiçbir şey değiştirilmedi.
cli-team-reset-kept-running = Yerel hizmet bu makinede çalışıyor, bu yüzden ekibi olduğu gibi tutuyor. "agora down" ile durdurun, bunu yeniden çalıştırın, sonra "agora" ile başlatın. Hiçbir şey değiştirilmedi.
cli-team-reset-kept-unreadable = { $path } okunamadı, bu yüzden bu makine Agora'nızdan hiçbir ekip almıyor. Yerel hizmet durmuşken o dosyayı kaldırın. Hiçbir şey değiştirilmedi.
cli-team-reset-kept-failed = Bu makinenin { $dir } içinde tuttuğu ekip değiştirilemedi. Hiçbir şey değiştirilmedi.
cli-team-grant-skip-disclosure = Lider, işlem yapmadan önce onayınızı istemeyen ajanlara da görev verebilir.

# Yerel akış izni
cli-flow-usage = Bu makinede agora wing flow status, agora wing flow off, agora wing flow give veya agora wing flow give_and_check çalıştırın. Yerel hizmet özel bir veri klasörü kullanıyorsa --data KLASÖR ekleyin.
cli-flow-status = { $file } dosyasındaki akış izni { $mode }.
cli-flow-applies = Makine izni yeniden bildirdiğinde pencerede görünür.
cli-flow-failed = { $file } politika dosyası okunamadı veya güncellenemedi: { $reason }
cli-flow-changed = Komut çalışırken { $file } politika dosyası değişti. Dosyayı kontrol edip komutu tekrar çalıştırın.

doctor-session-mismatch = { $detail } · Bir bildirim farklı bir konuşma belirtti. Kayıtlı konuşma değişmedi. Başka bir konuşma seçmek için ajan başlatırken önceki konuşmalar arasından seçim yapın.

cli-stop-progress = Durmadan önce üstlendiğiniz görevin ilerlemesini task_checkpoint ile kaydedin veya görevi task_release ile bırakın.

cli-ask-denied = Kişi bu araç kullanımını reddetti. Başka bir yolla yeniden denemeyin; bunun yerine ne yapılacağını kişiye sorun.

cli-task-uncertain = Görev değişmiş olabilir. Tekrar denemeden önce görev listesini kontrol edin.

cli-reason-curl-missing = curl kurulu değil.
cli-reason-no-random = Bu sistemde kullanılabilir bir rastgele sayı kaynağı yok.
cli-reason-unexpected-answer = Agora'nız bu komutun anlayamadığı bir yanıt döndürdü.
cli-reason-sign-failed = Bu makinenin terminal anahtarı isteği imzalayamadı.
cli-reason-fetch-failed = { $url } adresi alınamadı.
cli-reason-no-own-program = Programın kendi dosyası bulunamadı.
cli-reason-enroll-url = Adres wss:// ile başlamalıdır.
cli-client-unreachable = Agora'nıza ulaşılamadı.
cli-client-no-route = Bu sistemde Agora'nızın adresine ulaşan bir yol yok.
cli-client-refused = Kod veya belirteç kabul edilmedi.
cli-client-too-many = Çok fazla hatalı kod girildi; yeniden denemeden önce bekleyin.
pair-hub-no-answer = Agora yanıt vermedi. Çalışıyor mu? `agora` ya da `agora hub run` ile başlatın.
cli-link-uplink = Agora'nız bağlantı isteğini reddetti.
cli-link-closed = Bağlantı kapandı.
cli-link-silent = Agora'nız yanıt vermeyi bıraktı.
cli-link-suspended = Bu makine istek sırasında uykuya geçti.
cli-link-offers-changed = İstek sırasında bu makinenin kuralları değişti.
cli-link-event-refused = Agora'nız bir olayı reddetti.
cli-link-record-unreadable = Kayıtlı Agora adres kaydı okunamadı.
cli-link-record-not-set-aside = Önceki olay günlüğü kenara alınamadı.
cli-adapter-registry-https = Bağdaştırıcı kataloğu adresi https:// ile başlamalıdır.
cli-adapter-registry-malformed = Bağdaştırıcı kataloğu okunamayan bir yanıt gönderdi.
cli-adapter-registry-bad-signature = Bağdaştırıcı kataloğunun imzası eşleşmiyor.
cli-adapter-registry-expired = Bağdaştırıcı kataloğu dizininin süresi dolmuş.
cli-adapter-registry-rollback = Bağdaştırıcı kataloğu dizini daha önce görülenden daha eski.
cli-adapter-registry-hash-mismatch = Paket, bağdaştırıcı kataloğu diziniyle eşleşmiyor.
cli-adapter-unknown-package = Bağdaştırıcı kataloğunda { $name } adlı bir paket yok.
cli-adapter-unknown-publisher = Bilinmeyen yayımcı: { $publisher }.
cli-adapter-publisher-revoked = { $publisher } yayımcısının yetkisi kaldırılmış.
cli-adapter-state-unreadable = Bağdaştırıcı kataloğu sürüm durumu dosyası okunamadı.
cli-adapter-package-malformed = Paket arşivi bozuk veya desteklenmeyen bir biçimde.
cli-adapter-package-too-many-files = Paket çok fazla dosya içeriyor.
cli-adapter-package-too-large = Paket boyut sınırını aşıyor.
cli-adapter-package-no-manifest = Paketin üst düzeyinde manifest.toml yok.
cli-adapter-package-bad-manifest = Paket bildirimi geçersiz.
cli-adapter-package-refused = Paket kabul edilemiyor ({ $code }).
cli-reason-file-too-large = Dosya, bir sürüm dosyasının olabileceğinden büyük.
cli-reason-signature-not-text = İmza metin değil.
cli-reason-no-platform-release = Bu sistem için bir sürüm yok.
cli-reason-ssh-keygen-missing = ssh-keygen kurulu değil.
cli-reason-standard-input = Standart girdi okunamadı.
cli-adapter-registry-unsafe-name = Bağdaştırıcı kataloğu dizini, adı güvenli olmayan bir paket içeriyor.
