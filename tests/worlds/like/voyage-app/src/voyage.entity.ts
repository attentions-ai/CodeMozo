import { Column, Entity, OneToMany } from 'typeorm';
import { Remark } from './remark.entity';

@Entity()
export class Voyage {
  @Column()
  slug: string;

  @Column()
  harbor: string;

  @OneToMany(() => Remark, (remark) => remark.voyage)
  remarks: Remark[];
}
