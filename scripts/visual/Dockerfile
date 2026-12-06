# The one setup the visual baselines (apps/web/visual/) are made and checked in: run scripts/visual-regression.mjs through
# scripts/visual-regression-docker.mjs, on any machine and in CI. A screen's pixels follow the fonts, fontconfig and the Chromium build,
# so all three are pinned here: the base image by digest, the font packages by version (the set the baselines were first made with), and
# Chromium by the Playwright release that downloads it. Changing any of them rewrites the baselines in the same commit.
FROM --platform=linux/amd64 ubuntu:26.04@sha256:a8417def3fc37c2d8cf513fe69ef871d415a45a27847779fae461c5047710edd
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      ca-certificates nodejs npm \
      fontconfig=2.17.1-3ubuntu1 fontconfig-config=2.17.1-3ubuntu1 \
      fonts-noto-core=20201225-2build1 fonts-noto-mono=20201225-2build1 \
      fonts-dejavu-core=2.37-8build1 fonts-dejavu-mono=2.37-8build1 \
      fonts-noto-color-emoji=2.051-1build1 fonts-liberation=1:2.1.5-3build1 \
      libnss3 libnspr4 libatk1.0-0t64 libatk-bridge2.0-0t64 libcups2t64 libdrm2 libxkbcommon0 libxcomposite1 libxdamage1 \
      libxfixes3 libxrandr2 libgbm1 libpango-1.0-0 libcairo2 libasound2t64 libx11-6 libxcb1 libxext6 libdbus-1-3 libglib2.0-0t64 \
    && rm -rf /var/lib/apt/lists/*
ENV PW_DIR=/opt/pw PLAYWRIGHT_BROWSERS_PATH=/opt/pw/browsers
RUN npm install --prefix /opt/pw --no-save --no-package-lock playwright-core@1.64.0 \
    && /opt/pw/node_modules/.bin/playwright-core install --no-shell chromium \
    && chmod -R a+rX /opt/pw
