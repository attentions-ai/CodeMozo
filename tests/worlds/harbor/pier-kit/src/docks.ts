import { Entity, PrimaryColumn } from 'typeorm';

// TypeORM names a table with @Entity, or else after the class: dry_dock.
@Entity('docks')
export class Dock {
  @PrimaryColumn()
  id: number;
}

@Entity()
export class DryDock {
  @PrimaryColumn()
  id: number;
}
