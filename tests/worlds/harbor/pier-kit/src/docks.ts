import { Column, Entity, PrimaryColumn } from 'typeorm';

// TypeORM names a table with @Entity, or else after the class: dry_dock.
@Entity('docks')
export class Dock {
  @PrimaryColumn()
  id: number;

  @Column()
  free: boolean;

  // No column: TypeORM keeps only what a decorator marks.
  note?: string;
}

@Entity()
export class DryDock {
  @PrimaryColumn()
  id: number;

  @Column({ name: 'used' })
  inUse: boolean;
}
