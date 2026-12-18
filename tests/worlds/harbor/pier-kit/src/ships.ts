export interface Voyage {
  log(): string;
}

export class Vessel {
  constructor(public readonly name: string) {}

  sail(): Voyage {  // => ref ::Voyage
    return { log: () => this.name };  // => field ::Vessel.name
  }

  static make(name: string): Vessel {  // => ref ::Vessel
    return new Vessel(name);  // => call ::Vessel; call ::Vessel.constructor
  }
}

export class Tug extends Vessel {  // => inherits ::Vessel
  sail(): Voyage {  // => ref ::Voyage; overrides ::Vessel.sail
    return super.sail();  // => call ::Vessel.sail
  }
}
