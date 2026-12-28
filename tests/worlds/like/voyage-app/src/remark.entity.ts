import { Column, Entity, ManyToOne } from 'typeorm';
import { Voyage } from './voyage.entity';

@Entity()
export class Remark {
  @Column()
  text: string;

  @ManyToOne(() => Voyage)
  voyage: Voyage;
}
