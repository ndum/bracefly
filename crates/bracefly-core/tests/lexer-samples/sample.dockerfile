# syntax=docker/dockerfile:1
ARG VERSION=20
FROM --platform=linux/amd64 node:${VERSION}-alpine AS build

ENV NODE_ENV=production \
    PATH="/app/bin:$PATH" # no comment
ENV LEGACY some value
LABEL org.opencontainers.image.title="shop \"x\"" version='1.0'
WORKDIR /app
COPY --from=base --chown=node:node package*.json ./
RUN --mount=type=cache,target=/root/.npm \
    npm ci && \
    # A comment inside.
    if [ -f "$FILE" ]; then echo "yes"; fi
RUN ["npm", "run", "build"]
RUN <<EOT
#!/bin/sh
echo "hi"
EOT
EXPOSE 8080/tcp 443
HEALTHCHECK --interval=30s CMD curl -f http://localhost/ || exit 1
onbuild run make
USER $USER
CMD ["node", "server.js"]
ENTRYPOINT exec node server.js
