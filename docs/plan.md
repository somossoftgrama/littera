# littera: plan de trabajo

Decisiones tomadas (24 dic 2026):

- Nombre: **littera**
- Render: **wgpu** (Vulkan / DX12 / Metal / GL), con GL como backend obligatorio
  para GPUs viejas (la GT 730 de la PC de casa es Kepler).
- v1 usable: **ventana con tabs**.
- Plataformas: **Linux x86_64 + ARM y Windows 10/11**. macOS no es requisito.

## Presupuesto y medición real

| Métrica | Meta | Medido (24 dic, aarch64, release) |
|---|---|---|
| Binario | ≤ 4 MB | 4,051,016 bytes (4.05 MB, 3.86 MiB); 3,746,136 (3.75 MB) sin Wayland |
| RAM (RSS máximo) | ≤ 30 MB | Linux 101–106 MB (llvmpipe); Windows 11 + GT 730 + DX12: 152 MB WS; no alcanzable con wgpu |
| Arranque | ≤ 100 ms | Linux: 0.16–0.27 s a primer frame (0.07 s init del driver); Windows: 111 ms hasta ventana |
| Latencia de tecla | ≤ 5 ms | sin medir (hace falta sesión interactiva) |
| Scroll con `yes` | 60 fps | sin medir en GPU; el smoke en llvmpipe dibuja ~25 fps |

**Atribución de la RAM** (ejemplos de medición en `crates/littera-render/examples/wgpumem.rs` y
`fontmem.rs`):

| Etapa | RSS |
|---|---|
| proceso recién arrancado | 2 MB |
| tras crear el adaptador Vulkan (llvmpipe, por software) | 62 MB |
| tras crear el device wgpu | 77 MB (82 MB con `MemoryHints::MemoryUsage`) |
| base de fuentes (65 caras, `FontSystem::new`) | +0.3 MB |
| app completa (ventana, atlas, glifos, winit) | 101–106 MB |

Conclusión: con wgpu la meta de 30 MB no es alcanzable; el piso lo pone el driver
Vulkan (75 MB en este VPS sin GPU, con lavapipe). Lo que queda medir es una GPU
real (GT 730) en la PC de casa. Si el presupuesto de RAM fuera intocable, habría
que cambiar el renderizador (por ejemplo softbuffer por CPU), lo que choca con
la decisión de wgpu.

### Fase 0: núcleo headless (completa, 24 dic)

- `littera-vt`: parser `vte` + grilla + scrollback + alt screen + wide chars +
  combinantes + SGR (16/256/RGB, subparámetros con `:`) + modos DECSET/DECRST +
  charset DEC special graphics + respuestas DA/DSR/OSC color.
- OSC: 0/2 título, 7 cwd, 8 hipervínculos, 9/777 notificación, 52 portapapeles,
  133 marcas de prompt (A/B/C/D), 10/11/12 colores.
- `littera-pty`: spawn multiplataforma (ConPTY / openpty), resize, stdin.
- `vt-dump`: oráculo headless (corre en pty o replica bytes crudos).
- 60 tests + `scripts/difftest.sh` contra tmux (23 idénticos, 2 diferencias
  conocidas donde tmux se aparta del estándar).

### Fase 1: primera ventana (completa, 24 dic)

- `littera-vt`: reflujo en resize (primaria + historial, anchos completos,
  cursor en la misma posición lógica, tope de historial). 9 tests de reflujo y
  prueba de propiedad con 200 casos.
- `littera-input`: encode_key/encode_mouse con legacy, app cursor, kitty
  keyboard (flags 1, 2, 8, 16) y mouse SGR/X10. 69 tests.
- `littera-config`: TOML real con warnings de claves desconocidas, clamping,
  errores con nombre de clave, `default_path`, `parse_hex_color`. 22 tests y
  archivo de ejemplo.
- `littera-select`: selección lineal/bloque/palabra/línea y búsqueda con
  índices absolutos y vuelta circular. 68 tests.
- `littera-render`: wgpu 31 + cosmic-text 0.19, shaping por celda con fallback,
  atlas R8 1024x1024, quads con fondos, colores 16/256/RGB, bold/italic/dim/
  reverse/hidden/underline/strike, selección, cursor block/bar/underline,
  HiDPI por scale factor. 6 tests y ejemplo offscreen.
- `littera-app`: winit 0.30, superficie sRGB, tabs (modelo + atajos), teclado
  con IME, mouse, portapapeles (arboard), bracketed paste, título por OSC,
  `--screenshot` offscreen y `--window-smoke`.
- CI (`.github/workflows/ci.yml`): test Linux/Windows, difftest, screenshot,
  build de 3 targets y release en tags. Scripts `screenshot.sh`,
  `window-smoke.sh`, `window-capture.sh`, `package.sh`.
- Verificado en el VPS: 234 tests verdes; captura offscreen 900x520 con
  llvmpipe; ventana real bajo Xvfb (73 frames, 3224 celdas); paquete tar.gz.

Pendiente que se arrastra a fase 2:
- Vista de scrollback (desplazarse por el historial): el render solo pinta la
  pantalla viva; falta un `view_offset` en el terminal y su dibujo.
- Barra de tabs visible (hoy los atajos funcionan pero no se dibuja la barra).
- Reflujo en pantalla alternativa (sigue truncando y rellenando).
- Emoji a color (hoy máscara monocroma R8).
- Ligaduras (flag de config reservado).
- OSC 4/104 (paleta), 22 (cursor), 1337, DCS passthrough.
- Medir RAM, arranque y latencia.
- Probar el `.exe` en la PC de casa o en CI (Windows no se ejecutó aquí).
- Windows: `littera.exe` sale como subsistema de consola (PE32+ console), así que
  al abrirlo desde el Explorador aparece una ventana negra al lado de la terminal.
  Pasar a `windows_subsystem = "windows"` en release y usar `AttachConsole` para
  la salida de `--help`, `--screenshot` y errores.
- Windows: `--screenshot` y `--window-smoke` bajo SSH corren en Session 0; la
  ventana visible solo se puede probar con una tarea programada interactiva
  (`schtasks /it`), como en el skill pc-camera-screen-watch.
- Meta de tamaño alcanzada el 24 dic: 4.00 MB (desde 5.84 MB). Detalle de los
  recortes en el README; costo asumido: binario Linux no-PIE, sin tablas de
  unwind, y Wayland sin decoración del cliente.
- El CI de GitHub (repo privado) ya corre test,
  difftest, screenshot, build y release; falta ver la primera corrida verde
  completa.

### Fase 2: lo que lo vuelve tuyo (completa, 24 dic)

Hecho y verificado (462 tests, capturas offscreen):

- Vista de scrollback: `display_offset`, rueda y atajos, anclaje al llegar
  salida nueva, retorno al fondo al teclear, cursor oculto con la vista arriba.
- Búsqueda con footer en vivo (`/q` o `?q`, contador n/m, foco circular) y
  resaltado de todos los matches y del enfocado.
- Barra de pestañas clicable con cierre por pestaña y botón central.
- Keybindings desde `[keys]` con filtros por modo (`Vi|~Search:Ctrl+Shift+F`),
  una sola sintaxis compartida con el parser de config.
- Recarga en caliente de config, import de archivos, zoom de fuente.
- Vi mode (movimientos, selección v/V/Ctrl+v, búsqueda, abrir URL).
- Hints (URL, ruta, hash, IPv4) con etiquetas y filtro por teclado.
- Box drawing, bloques, sextantes y powerline dibujados por geometría.
- Shift anula el mouse reporting; modo 1007 (rueda en alt screen manda flechas).
- Política de OSC 52, copiar al seleccionar, campana con comando y flash visual,
  confirmación al cerrar con proceso vivo, `--hold`, incrementos de
  redimensionado, ocultar el puntero al escribir, cursor hueco sin foco.
- Protocolo: DECRQM, pila de título (CSI 22/23 t), OSC 4/104/110/111/112.

Segunda pasada (24 dic, tarde): OSC 133 con salto entre prompts (`Ctrl+Shift+Up/Down`,
marcas en líneas absolutas que sobreviven al scroll y se podan al recortar el
historial), OSC 7 (pestaña nueva en el cwd actual), OSC 8 con Ctrl+clic y cursor
mano en hover, notificaciones OSC 9/777 (footer, atención de ventana y
`bell.command` con `LITTERA_NOTIFY`), salida sincronizada 2026 con buffer por
pestaña y tope de 150 ms, renombrar pestaña (F2) y moverla
(`Ctrl+Shift+Alt+Left/Right`), y el ejecutable de Windows pasa a subsistema
`windows` con `AttachConsole` para la CLI.

Pendiente:

- Modo unicode 2027 (ancho por grupos de grafemas).
- Tamaño: resuelto por la vía de features. `wayland` es feature opcional de
  `littera-app`: el build por defecto (Wayland + X11) queda en 4,051,016 bytes
  (3.86 MiB) y `--no-default-features` (solo X11, corre bajo XWayland) en
  3,746,136 bytes (3.75 MB, 3.57 MiB). El experimento de quitar flate2 ahorraba
  solo 20 KB y multiplicaba x150 el PNG por captura, así que se descartó.
- Medir en la PC: RSS y arranque con GPU real, y la prueba interactiva de
  Windows (el vigilante espera a que la PC de pruebas vuelva a Tailscale).

### Fase 3: distribución

- Releases Linux x86_64/ARM (musl estático) y Windows MSVC.
- Recorte de binario: backends de naga, portapapeles más liviano, shaping sin
  el layout de cosmic-text.
- Benchmarks: vtebench + arranque, RAM y latencia de tecla.

### Fase 4: opcional

- Protocolo de gráficos kitty / sixel.
- Bidi.
- Ligaduras avanzadas (swash).

## Ideas revisadas en Alacritty (24 dic 2026)

Comparado contra `alacritty(5)`, `alacritty-escapes(7)`, `docs/features.md` y el
changelog hasta 0.18-dev. Solo se anota lo que no estaba ya en este plan.

Candidatas, por valor para un power user:

1. **Dibujo propio de box drawing, bloques y powerline** (U+2500..259F,
   U+1FB00..1FB3B, U+E0B0..E0B3). Se pintan con geometría en vez de glifos de
   fuente: bordes nítidos, sin huecos entre celdas y powerline sin Nerd Font.
   Esfuerzo bajo/medio, impacto alto.
2. **Shift anula el mouse reporting** (seleccionar texto aunque vim o htop
   capturen el mouse) y **modo 1007**: rueda en pantalla alternativa envía
   flechas, para `man` y `less`. Chico y muy usado.
3. **Vi mode**: cursor de teclado sobre el viewport y el scrollback, con
   movimientos, selección (normal, línea, bloque, semántica), búsqueda con `/`
   y `?`, `y` para copiar y Enter para abrir URL. Complemento natural de la
   vista de scrollback; mediano.
4. **Hints**: etiquetas de teclado sobre URLs, rutas o hashes detectados, para
   copiar, abrir o seleccionar sin mouse. Ojo: el crate `regex` pesa; se puede
   empezar con patrones fijos (URL, ruta, hash) y sin regex general.
5. **Política de OSC 52** (`terminal.osc52 = only_copy | disabled | copy_paste`):
   hoy cualquier aplicación puede escribir el portapapeles. Por defecto dejar
   copiar y bloquear pegar. Chico.
6. **Campana configurable**: `bell.command` (ejecuta un programa, sirve de
   notificación multiplataforma sin código por plataforma) y campana visual con
   duración y color. Chico/medio.
7. **Detalles de protocolo y UX que faltan**: responder DECRQM (`CSI ? $ p`),
   pila de título (`CSI 22/23 t`), cursor hueco cuando la ventana no tiene foco,
   `resize_increments` (redimensionar por celdas), copiar al seleccionar
   (selección primaria en Linux), confirmar al cerrar con proceso vivo, `--hold`
   para no cerrar al terminar el comando, `import` de config, filtros por modo
   en `[keys]` (`mode = "Vi"`), ocultar el puntero al escribir, multiplicador de
   rueda, `semantic_escape_chars`, negrita con color brillante, `indexed_colors`
   (overrides 16..255), `font.offset` y `glyph_offset`.

Descartadas o ya cubiertas: OSC 133, salida sincronizada 2026, kitty keyboard,
OSC 8, OSC 4/104, alt screen, reflow, IME (commit), búsqueda (lógica lista) y
recarga en caliente ya estaban en el plan. IPC de múltiples ventanas en un
proceso, `--daemon` sin ventana, `alacritty migrate`, terminfo propio y las
opciones exclusivas de macOS no aportan sobre tabs y multiplataforma.

## Riesgos vivos

1. **IME** (acentos muertos, AltGr, CJK): implementado con heurística (AltGr
   como texto, Commit suprime el texto del key event); falta probarlo con
   teclados reales.
2. **ConPTY**: requiere Win10 1809+ y reescribe la salida.
3. **GT 730**: wgpu debe caer a GL; el backend GL está compilado en Linux y
   Windows, pero no se probó en esa GPU.
4. **X11 en el VPS**: winit exige `libxkbcommon-x11`; no está instalado en
   sistema (se usó una copia extraída en un directorio temporal).
5. **macOS**: fuera de alcance; el CI lo compila pero no se ejecutó.
