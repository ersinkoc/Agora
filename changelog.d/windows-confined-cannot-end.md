- Windows confinement (still off by default): a confined agent can no longer end the node, the holder, your shell or your other
  programs, nor take a name in your session that another program is about to use. Its token no longer holds your logon session; its
  own identity gets just what its programs need on your window station and desktop while it runs. Windows PowerShell 5.1 still does
  not start confined (`agora doctor` says why); a confined Shell runs cmd.
