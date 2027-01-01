# Bildirim metinleri, alıcının dilinde üretilir. Sade sözcükler, iç terim yok.

notify-agent-blocked = { $agent } sizi bekliyor.
notify-agent-done = { $agent } işini bitirdi.
notify-approval-requested = { $agent } onayınızı istiyor.
notify-task-completed = Bir görev tamamlandı: { $task }.
notify-node-offline = { $machine } çevrimdışı oldu.
notify-budget-threshold = Harcamanız, bütçenizin %{ $percent } düzeyine ulaştı.
notify-update-available = Bir güncelleme var: { $version }.
notify-digest =
    { $count ->
        [one] Siz yokken 1 gelişme oldu.
       *[other] Siz yokken { $count } gelişme oldu.
    }

notify-pair-requested = { $count ->
    [one] Agora'nıza bir katılma isteği geldi. Yanıtlamadan önce Agora'yı açıp numarayı karşılaştırın.
   *[other] Agora'nıza { $count } katılma isteği geldi. Yanıtlamadan önce Agora'yı açıp numaraları karşılaştırın.
}
notify-title = Agora
notify-test = Agora bildirimleri çalışıyor.
notify-desktop-approvals =
    { $count ->
        [one] Bir istek onayınızı bekliyor.
       *[other] { $count } istek onayınızı bekliyor.
    }
