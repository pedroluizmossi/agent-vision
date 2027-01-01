import { expect, test } from "vitest";
import { audioInputOptions } from "./devices";

const mic = (deviceId: string, label: string, kind: MediaDeviceKind = "audioinput") => ({ kind, deviceId, label });
const fallback = (n: number) => `Entrada ${n}`;

test("colapsa variantes ALSA na melhor opção de cada entrada e descarta saídas", () => {
  const options = audioInputOptions([
    mic("default", "Default"),
    mic("yamaha-hw", "Yamaha AG03MK2, USB Audio-Direct hardware device without any conversions"),
    mic("yamaha-plughw", "Yamaha AG03MK2, USB Audio-Hardware device with all software conversions"),
    mic("yamaha-sysdefault", "Yamaha AG03MK2, USB Audio-Default Audio Device"),
    mic("yamaha-front", "Yamaha AG03MK2, USB Audio-Front output / input"),
    mic("yamaha-dsnoop", "Yamaha AG03MK2, USB Audio-Direct sample snooping device"),
    mic("yamaha-usbstream", "Yamaha AG03MK2-USB Stream Output"),
    mic("nvidia-usbstream", "HDA NVidia-USB Stream Output"),
    mic("alc-hw", "HD-Audio Generic, ALC892 Analog-Direct hardware device without any conversions"),
    mic("alc-alt-hw", "HD-Audio Generic, ALC892 Alt Analog-Direct hardware device without any conversions"),
    mic("alc-plughw", "HD-Audio Generic, ALC892 Analog-Hardware device with all software conversions"),
    mic("alc-alt-plughw", "HD-Audio Generic, ALC892 Alt Analog-Hardware device with all software conversions"),
    mic("alc-sysdefault", "HD-Audio Generic, ALC892 Analog-Default Audio Device"),
    mic("alc-front", "HD-Audio Generic, ALC892 Analog-Front output / input"),
    mic("alc-dsnoop", "HD-Audio Generic, ALC892 Analog-Direct sample snooping device"),
    mic("alc-alt-dsnoop", "HD-Audio Generic, ALC892 Alt Analog-Direct sample snooping device"),
    mic("alc-usbstream", "HD-Audio Generic-USB Stream Output"),
  ], fallback);

  expect(options).toEqual([
    { value: "yamaha-sysdefault", label: "Yamaha AG03MK2, USB Audio" },
    { value: "alc-sysdefault", label: "HD-Audio Generic, ALC892 Analog" },
    { value: "alc-alt-plughw", label: "HD-Audio Generic, ALC892 Alt Analog" },
  ]);
});

test("tira communications e outros tipos, mas preserva microfones reais com o mesmo nome", () => {
  const options = audioInputOptions([
    mic("default", "Padrão - Blue Yeti"),
    mic("communications", "Comunicações - Blue Yeti"),
    mic("out-1", "Caixa de som", "audiooutput"),
    mic("", "Sem permissão"),
    mic("yeti-1", "Blue Yeti"),
    mic("yeti-2", "Blue Yeti"),
    mic("sem-nome", ""),
  ], fallback);

  expect(options).toEqual([
    { value: "yeti-1", label: "Blue Yeti" },
    { value: "yeti-2", label: "Blue Yeti" },
    { value: "sem-nome", label: "Entrada 3" },
  ]);
});
