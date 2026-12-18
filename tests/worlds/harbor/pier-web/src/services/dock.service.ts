import { Dock } from '@harbor/pier-kit/src/docks';  // => import pier-kit:src/docks.ts::Dock

interface Db {
  query(sql: string): Promise<Dock[]>;  // => ref pier-kit:src/docks.ts::Dock
}

export class DockService {
  constructor(private readonly db: Db) {}  // => ref ::Db

  free(): Promise<Dock[]> {  // => ref pier-kit:src/docks.ts::Dock
    return this.db.query('SELECT * FROM docks WHERE free');  // => table pier-kit:src/docks.ts::Dock; field ::DockService.db; call ::Db.query; column pier-kit:src/docks.ts::Dock.free
  }

  inPort(port: string): Promise<Dock[]> {  // => ref pier-kit:src/docks.ts::Dock
    return this.db.query(`SELECT * FROM "${port}".\`docks\` WHERE free`);  // => table pier-kit:src/docks.ts::Dock; field ::DockService.db; call ::Db.query; column pier-kit:src/docks.ts::Dock.free
  }

  dry(): Promise<Dock[]> {  // => ref pier-kit:src/docks.ts::Dock
    return this.db.query(`UPDATE dry_dock SET used = true`);  // => table pier-kit:src/docks.ts::DryDock; field ::DockService.db; call ::Db.query; column pier-kit:src/docks.ts::DryDock.inUse
  }
}
