# redup-bootstrap-cli

Утилита `bt` платформы `redup.rust.bootstrap`: диагностика и управление службами.

```bash
bt info 127.0.0.1:4200
bt health 127.0.0.1:4200 --service '*'
bt metrics 127.0.0.1:4200
bt ping 127.0.0.1:4200 --count 4
```

Команды: `ping`, `health`, `metrics`, `bench`, `info`, `reflection`, `watch`, `halt`,
`change-logging`, `consume-logs`, `memory`, `dump`, `traffic`, `request`; встроенные `version`,
`help` и `mcp`. Адрес по умолчанию — `127.0.0.1:4200`; его принимает каждая команда
позиционным аргументом.

`bt mcp` поднимает сервер MCP на стандартных потоках: те же команды доступны языковым моделям
как инструменты (кроме `watch`, `halt`, `consume-logs` и `traffic`).

## Ограничения

- Соединения TLS (`https`, `grpcs`) пока не поддерживаются: фабрика клиентов платформы их
  не открывает.
