import { Repository } from 'typeorm';
import { CreateRemarkDto } from './dto/create-remark';
import { Remark } from './remark.entity';
import { Voyage } from './voyage.entity';

export class VoyageService {
  constructor(
    private readonly voyages: Repository<Voyage>,
    private readonly remarkRepository: Repository<Remark>,
  ) {}

  async findOne(slug: string): Promise<Voyage> {
    return this.voyages.findOne({ slug });
  }

  async findByHarbor(harbor: string): Promise<Voyage[]> {
    return this.voyages.find({ harbor });
  }

  async create(slug: string, harbor: string): Promise<Voyage> {
    const voyage = new Voyage();
    voyage.slug = slug;
    voyage.harbor = harbor;
    voyage.remarks = [];
    return this.voyages.save(voyage);
  }

  /** Puts a remark in the log of a voyage */
  async addRemark(slug: string, body: CreateRemarkDto): Promise<Voyage> {
    const voyage = await this.findOne(slug);
    const remark = new Remark();
    remark.text = body.text;
    await this.remarkRepository.save(remark);
    voyage.remarks.push(remark);
    return this.voyages.save(voyage);
  }

  async findRemarks(slug: string): Promise<Remark[]> {
    const voyage = await this.findOne(slug);
    return voyage.remarks;
  }

  async rename(slug: string, name: string): Promise<Voyage> {
    const voyage = await this.findOne(slug);
    voyage.slug = name;
    return this.voyages.save(voyage);
  }

  async move(slug: string, harbor: string): Promise<Voyage> {
    const voyage = await this.findOne(slug);
    voyage.harbor = harbor;
    return this.voyages.save(voyage);
  }

  async remove(slug: string): Promise<void> {
    await this.voyages.delete({ slug });
  }

  async count(): Promise<number> {
    const all = await this.voyages.find({});
    return all.length;
  }

  async isKnown(slug: string): Promise<boolean> {
    const voyage = await this.findOne(slug);
    return voyage !== undefined;
  }
}
