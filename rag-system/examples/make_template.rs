use std::error::Error;

use rdocx::Document;

fn main() -> Result<(), Box<dyn Error>> {
    let mut document = Document::new();
    document.add_paragraph("Рапорт об увольнении");
    document.add_paragraph("ФИО: {{fio}}");
    document.add_paragraph("Должность: {{position}}");
    document.add_paragraph("Дата: {{date}}");
    document.add_paragraph("Основание: {{osnovanie}}");
    document.add_paragraph("Текст: {{text}}");
    document.add_paragraph("Подпись: {{signature}}");
    document.save("templates/report.docx")?;
    println!("templates/report.docx создан");
    Ok(())
}